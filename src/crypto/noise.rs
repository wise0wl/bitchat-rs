use snow::{Builder, HandshakeState, TransportState};
use x25519_dalek::{StaticSecret, PublicKey};
use rand::rngs::OsRng;
use std::collections::HashMap;
use crate::crypto::CryptoError;
use crate::types::PeerID;

/// Noise protocol pattern: XX_25519_ChaChaPoly_BLAKE2b
const NOISE_PATTERN: &str = "Noise_XX_25519_ChaChaPoly_BLAKE2b";

/// Noise session state for a peer
pub struct NoiseSession {
    transport: TransportState,
}

impl NoiseSession {
    /// Encrypt a message
    pub fn encrypt(&mut self, plaintext: &[u8]) -> Result<Vec<u8>, CryptoError> {
        let mut ciphertext = vec![0u8; plaintext.len() + 16]; // +16 for tag
        let len = self.transport
            .write_message(plaintext, &mut ciphertext)
            .map_err(|e| CryptoError::EncryptionFailed(e.to_string()))?;
        
        ciphertext.truncate(len);
        Ok(ciphertext)
    }
    
    /// Decrypt a message
    pub fn decrypt(&mut self, ciphertext: &[u8]) -> Result<Vec<u8>, CryptoError> {
        let mut plaintext = vec![0u8; ciphertext.len()];
        let len = self.transport
            .read_message(ciphertext, &mut plaintext)
            .map_err(|e| CryptoError::DecryptionFailed(e.to_string()))?;
        
        plaintext.truncate(len);
        Ok(plaintext)
    }
}

/// Noise handshake manager
pub struct NoiseHandshake {
    /// Static keypair for this node
    static_key: StaticSecret,
    
    /// Active sessions with peers
    sessions: HashMap<PeerID, NoiseSession>,
}

impl NoiseHandshake {
    /// Create a new Noise handshake manager
    pub fn new() -> Self {
        let static_key = StaticSecret::random_from_rng(&mut OsRng);
        
        NoiseHandshake {
            static_key,
            sessions: HashMap::new(),
        }
    }
    
    /// Get the static public key for announcements
    pub fn static_public_key(&self) -> [u8; 32] {
        PublicKey::from(&self.static_key).to_bytes()
    }
    
    /// Initiate a handshake with a peer (as initiator)
    pub fn initiate_handshake(&self) -> Result<(HandshakeState, Vec<u8>), CryptoError> {
        let builder = Builder::new(NOISE_PATTERN.parse().unwrap());
        let mut handshake = builder
            .local_private_key(&self.static_key.to_bytes())
            .build_initiator()
            .map_err(|e| CryptoError::NoiseHandshakeFailed(e.to_string()))?;
        
        // Send first message (e, es, s, ss)
        let mut buffer = vec![0u8; 256];
        let len = handshake
            .write_message(&[], &mut buffer)
            .map_err(|e| CryptoError::NoiseHandshakeFailed(e.to_string()))?;
        
        buffer.truncate(len);
        Ok((handshake, buffer))
    }
    
    /// Respond to a handshake (as responder)
    pub fn respond_to_handshake(&self, initiator_msg: &[u8]) -> Result<(HandshakeState, Vec<u8>), CryptoError> {
        let builder = Builder::new(NOISE_PATTERN.parse().unwrap());
        let mut handshake = builder
            .local_private_key(&self.static_key.to_bytes())
            .build_responder()
            .map_err(|e| CryptoError::NoiseHandshakeFailed(e.to_string()))?;
        
        // Read initiator's message
        let mut buffer = vec![0u8; 256];
        handshake
            .read_message(initiator_msg, &mut buffer)
            .map_err(|e| CryptoError::NoiseHandshakeFailed(e.to_string()))?;
        
        // Send response (e, ee, se)
        let mut response = vec![0u8; 256];
        let len = handshake
            .write_message(&[], &mut response)
            .map_err(|e| CryptoError::NoiseHandshakeFailed(e.to_string()))?;
        
        response.truncate(len);
        Ok((handshake, response))
    }
    
    /// Complete handshake and store session
    pub fn complete_handshake(
        &mut self,
        peer_id: PeerID,
        handshake: HandshakeState,
        final_msg: Option<&[u8]>,
    ) -> Result<(), CryptoError> {
        let mut handshake = handshake;
        
        // Process final message if present
        if let Some(msg) = final_msg {
            let mut buffer = vec![0u8; 256];
            handshake
                .read_message(msg, &mut buffer)
                .map_err(|e| CryptoError::NoiseHandshakeFailed(e.to_string()))?;
        }
        
        // Transition to transport mode
        let transport = handshake
            .into_transport_mode()
            .map_err(|e| CryptoError::NoiseHandshakeFailed(e.to_string()))?;
        
        // Store session
        self.sessions.insert(peer_id, NoiseSession { transport });
        
        Ok(())
    }
    
    /// Get an active session for a peer
    pub fn get_session(&mut self, peer_id: &PeerID) -> Option<&mut NoiseSession> {
        self.sessions.get_mut(peer_id)
    }
    
    /// Check if we have a session with a peer
    pub fn has_session(&self, peer_id: &PeerID) -> bool {
        self.sessions.contains_key(peer_id)
    }
    
    /// Remove a session
    pub fn remove_session(&mut self, peer_id: &PeerID) {
        self.sessions.remove(peer_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    
    #[test]
    fn test_noise_handshake() {
        // Create two nodes
        let mut alice = NoiseHandshake::new();
        let mut bob = NoiseHandshake::new();
        
        let alice_id = PeerID([1, 2, 3, 4, 5, 6, 7, 8]);
        let bob_id = PeerID([8, 7, 6, 5, 4, 3, 2, 1]);
        
        // XX pattern: 3-way handshake
        // 1. Alice -> Bob: e
        let (mut alice_handshake, msg1) = alice.initiate_handshake().unwrap();
        assert!(!alice_handshake.is_handshake_finished());
        
        // 2. Bob -> Alice: e, ee, s, es
        let (mut bob_handshake, msg2) = bob.respond_to_handshake(&msg1).unwrap();
        assert!(!bob_handshake.is_handshake_finished());
        
        // 3. Alice -> Bob: s, se (final message)
        let mut buffer = vec![0u8; 256];
        let _ = alice_handshake.read_message(&msg2, &mut buffer).unwrap();
        
        // After Alice reads msg2, she sends msg3
        let mut msg3 = vec![0u8; 256];
        let msg3_len = alice_handshake.write_message(b"", &mut msg3).unwrap();
        msg3.truncate(msg3_len);
        
        // Now alice's handshake is finished
        assert!(alice_handshake.is_handshake_finished());
        
        // Bob reads the final message
        let mut final_buffer = vec![0u8; 256];
        let _ = bob_handshake.read_message(&msg3, &mut final_buffer).unwrap();
        
        // Now bob's handshake is also finished
        assert!(bob_handshake.is_handshake_finished());
        
        // Complete handshakes
        alice.complete_handshake(bob_id.clone(), alice_handshake, None).unwrap();
        bob.complete_handshake(alice_id.clone(), bob_handshake, None).unwrap();
        
        // Test encryption/decryption
        let plaintext = b"Hello, Bob!";
        let alice_session = alice.get_session(&bob_id).unwrap();
        let ciphertext = alice_session.encrypt(plaintext).unwrap();
        
        let bob_session = bob.get_session(&alice_id).unwrap();
        let decrypted = bob_session.decrypt(&ciphertext).unwrap();
        
        assert_eq!(plaintext, &decrypted[..]);
    }
    
    #[test]
    fn test_public_key_generation() {
        let handshake = NoiseHandshake::new();
        let public_key = handshake.static_public_key();
        assert_eq!(public_key.len(), 32);
    }
}
