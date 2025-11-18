use ed25519_dalek::{Signer, Verifier, SigningKey, VerifyingKey, Signature};
use rand::rngs::OsRng;
use crate::crypto::CryptoError;
use crate::protocol::BitchatPacket;

/// Ed25519 signing keypair for packet authentication
#[derive(Clone)]
pub struct SigningKeyPair {
    signing_key: SigningKey,
    verifying_key: VerifyingKey,
}

impl SigningKeyPair {
    /// Create a new signing manager with generated Ed25519 keypair
    pub fn new() -> Result<Self, CryptoError> {
        let signing_key = SigningKey::generate(&mut OsRng);
        let verifying_key = signing_key.verifying_key();

        Ok(Self {
            signing_key,
            verifying_key,
        })
    }

    /// Pad signing data to match iOS MessagePadding.swift behavior
    /// iOS pads to block sizes [256, 512, 1024, 2048] using PKCS#7 padding
    fn pad_signing_data(data: Vec<u8>) -> Vec<u8> {
        const BLOCK_SIZES: [usize; 4] = [256, 512, 1024, 2048];
        
        // Account for encryption overhead (~16 bytes for AES-GCM tag) like iOS does
        let total_size = data.len() + 16;
        
        // Find smallest block that fits
        let target_size = BLOCK_SIZES.iter()
            .find(|&&size| total_size <= size)
            .copied()
            .unwrap_or(data.len()); // For very large messages, use original size
        
        // No padding needed if already at target or larger
        if data.len() >= target_size {
            return data;
        }
        
        let padding_needed = target_size - data.len();
        
        // Constrain to 255 to fit single-byte pad length marker (PKCS#7 limit)
        if padding_needed > 255 {
            return data;
        }
        
        // PKCS#7: All pad bytes equal the pad length
        let mut padded = data;
        padded.extend(std::iter::repeat(padding_needed as u8).take(padding_needed));
        padded
    }
    
    /// Get the public verifying key as a 32-byte array
    pub fn public_key(&self) -> [u8; 32] {
        self.verifying_key.to_bytes()
    }
    
    /// Get the public verifying key bytes (alias for consistency)
    pub fn public_key_bytes(&self) -> [u8; 32] {
        self.verifying_key.to_bytes()
    }
    
    /// Verify a signature against data using our public key
    fn verify_signature(&self, signature: &[u8; 64], data: &[u8]) -> Result<(), CryptoError> {
        let sig_obj = Signature::from_bytes(signature);
        self.verifying_key
            .verify(data, &sig_obj)
            .map_err(|_| CryptoError::InvalidSignature)
    }
    
    /// Sign a packet (modifies packet in place to add signature)
    pub fn sign_packet(&self, packet: &mut BitchatPacket) -> Result<(), CryptoError> {
        // Create signing payload: all fields except signature, using TTL=0
        // Must match iOS's toBinaryDataForSigning() which calls BinaryProtocol.encode()
        let mut signing_data = Vec::new();
        signing_data.push(packet.version);
        signing_data.push(packet.msg_type);
        signing_data.push(0); // TTL = 0 for signing (ensures relay compatibility)
        signing_data.extend_from_slice(&packet.timestamp.to_be_bytes());
        
        // Use existing flags but remove signature bit
        // Don't recalculate route flag - use what's already in the packet
        let flags_for_signing = packet.flags & !0x02; // Remove signature flag only
        signing_data.push(flags_for_signing);
        
        // Add payload length (ONLY the payload, not including route which comes after)
        let payload_len = packet.payload.len() as u16;
        tracing::debug!("🔢 Signing: payload_len={} (0x{:04x}) - just payload, no route", payload_len, payload_len);
        signing_data.extend_from_slice(&payload_len.to_be_bytes());
        
        signing_data.extend_from_slice(&packet.sender_id);
        
        if let Some(recipient) = &packet.recipient_id {
            signing_data.extend_from_slice(recipient);
        }
        
        // NOTE: v1.4.4 does NOT support route field - skipping route in signing data for compatibility
        
        signing_data.extend_from_slice(&packet.payload);
        
        // CRITICAL: iOS pads signing data using PKCS#7 to block sizes [256, 512, 1024, 2048]
        // This matches MessagePadding.swift optimalBlockSize() and pad() functions
        tracing::debug!("📝 Signing data length (before padding): {} bytes", signing_data.len());
        let padded_signing_data = Self::pad_signing_data(signing_data);
        tracing::debug!("📝 Signing data length (after padding): {} bytes", padded_signing_data.len());
        tracing::debug!("📝 SIGNING WITH KEY: {:02x?}", self.verifying_key.to_bytes());
        tracing::debug!("📝 First 32 bytes of padded signing data: {:02x?}", &padded_signing_data[..padded_signing_data.len().min(32)]);
        tracing::debug!("📝 Last 32 bytes of padded signing data: {:02x?}", &padded_signing_data[padded_signing_data.len().saturating_sub(32)..]);
        
        // Sign the PADDED data (to match iOS behavior)
        let signature = self.signing_key.sign(&padded_signing_data);
        let sig_bytes = signature.to_bytes();
        
        // VERIFY our own signature immediately to ensure it's valid
        if let Err(e) = self.verify_signature(&sig_bytes, &padded_signing_data) {
            tracing::error!("❌ CRITICAL: Our own signature verification failed: {:?}", e);
            return Err(e);
        }
        tracing::debug!("✅ Self-verification passed - our signature is valid (signed padded data)");
        
        // Store signature in packet
        packet.signature = Some(sig_bytes);
        packet.flags |= 0x02; // FLAG_HAS_SIGNATURE
        
        Ok(())
    }
}

/// Verify a packet signature
pub fn verify_signature(packet: &BitchatPacket, public_key: &[u8; 32]) -> Result<(), CryptoError> {
    let signature = packet.signature
        .as_ref()
        .ok_or(CryptoError::InvalidSignature)?;
    
    // Reconstruct signing payload with TTL = 0 and flags WITHOUT signature bit
    // Must match iOS's toBinaryDataForSigning() which calls BinaryProtocol.encode()
    let mut signing_data = Vec::new();
    signing_data.push(packet.version);
    signing_data.push(packet.msg_type);
    signing_data.push(0); // TTL = 0 for verification
    signing_data.extend_from_slice(&packet.timestamp.to_be_bytes());
    
    // Use existing flags but remove signature bit  
    // Don't recalculate route flag - use what's already in the packet
    let flags_for_verification = packet.flags & !0x02; // Remove signature flag only
    signing_data.push(flags_for_verification);
    
    // Add payload length (ONLY the payload, not including route which comes after)
    let payload_len = packet.payload.len() as u16;
    tracing::debug!("🔍 Verifying: payload_len={} (0x{:04x}) - just payload, no route", payload_len, payload_len);
    signing_data.extend_from_slice(&payload_len.to_be_bytes());
    
    signing_data.extend_from_slice(&packet.sender_id);
    
    if let Some(recipient) = &packet.recipient_id {
        signing_data.extend_from_slice(recipient);
    }
    
    // NOTE: v1.4.4 does NOT support route field - skipping route in verification for compatibility
    
    signing_data.extend_from_slice(&packet.payload);
    
    // CRITICAL: iOS pads signing data, so we must pad for verification too
    tracing::debug!("🔍 Verify: Signing data length (before padding): {} bytes", signing_data.len());
    let padded_signing_data = SigningKeyPair::pad_signing_data(signing_data);
    tracing::debug!("🔍 Verify: Signing data length (after padding): {} bytes", padded_signing_data.len());
    
    // Log verification details
    tracing::debug!("🔍 Verify: Total padded data {} bytes, first 32: {:02x?}", 
        padded_signing_data.len(), &padded_signing_data[..padded_signing_data.len().min(32)]);
    tracing::debug!("🔍 Verify: Public key (first 8): {:02x?}, Signature (first 16): {:02x?}",
        &public_key[..8], &signature[..16]);
    
    // Parse public key and signature
    let verifying_key = VerifyingKey::from_bytes(public_key)
        .map_err(|e| {
            tracing::debug!("🔍 Verify: Failed to parse public key: {:?}", e);
            CryptoError::InvalidSignature
        })?;
    
    let sig_obj = Signature::from_bytes(signature);
    
    // Verify against PADDED data (to match iOS behavior)
    verifying_key.verify(&padded_signing_data, &sig_obj)
        .map_err(|e| {
            tracing::debug!("🔍 Verify: Signature verification failed: {:?}", e);
            CryptoError::InvalidSignature
        })?;
    
    tracing::debug!("✅ Verify: Signature verified successfully!");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::PeerID;
    use crate::protocol::MessageType;
    
    #[test]
    fn test_keypair_generation() {
        let keypair = SigningKeyPair::generate().unwrap();
        let public_key = keypair.public_key_bytes();
        assert_eq!(public_key.len(), 32);
    }
    
    #[test]
    fn test_sign_and_verify_packet() {
        let keypair = SigningKeyPair::generate().unwrap();
        let peer_id = PeerID([1, 2, 3, 4, 5, 6, 7, 8]);
        
        let mut packet = BitchatPacket::new(
            MessageType::Message,
            peer_id,
            b"Hello, World!".to_vec(),
            7,
        );
        
        // Sign the packet
        keypair.sign_packet(&mut packet).unwrap();
        assert!(packet.signature.is_some());
        
        // Verify the signature
        let public_key = keypair.public_key_bytes();
        verify_signature(&packet, &public_key).unwrap();
    }
    
    #[test]
    fn test_verify_fails_with_wrong_key() {
        let keypair1 = SigningKeyPair::generate().unwrap();
        let keypair2 = SigningKeyPair::generate().unwrap();
        let peer_id = PeerID([1, 2, 3, 4, 5, 6, 7, 8]);
        
        let mut packet = BitchatPacket::new(
            MessageType::Message,
            peer_id,
            b"Hello, World!".to_vec(),
            7,
        );
        
        // Sign with keypair1
        keypair1.sign_packet(&mut packet).unwrap();
        
        // Verify with keypair2's public key (should fail)
        let wrong_public_key = keypair2.public_key_bytes();
        assert!(verify_signature(&packet, &wrong_public_key).is_err());
    }
    
    #[test]
    fn test_verify_fails_with_modified_payload() {
        let keypair = SigningKeyPair::generate().unwrap();
        let peer_id = PeerID([1, 2, 3, 4, 5, 6, 7, 8]);
        
        let mut packet = BitchatPacket::new(
            MessageType::Message,
            peer_id,
            b"Hello, World!".to_vec(),
            7,
        );
        
        // Sign the packet
        keypair.sign_packet(&mut packet).unwrap();
        
        // Modify payload after signing
        packet.payload = b"Modified content!".to_vec();
        
        // Verification should fail
        let public_key = keypair.public_key_bytes();
        assert!(verify_signature(&packet, &public_key).is_err());
    }
}
