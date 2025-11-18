use serde::{Deserialize, Serialize};
use std::fmt;

/// Peer identifier - 8-byte truncated hex string
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PeerID(pub [u8; 8]);

impl PeerID {
    pub fn from_hex(hex: &str) -> Option<Self> {
        let bytes = hex::decode(hex).ok()?;
        if bytes.len() >= 8 {
            let mut id = [0u8; 8];
            id.copy_from_slice(&bytes[..8]);
            Some(PeerID(id))
        } else {
            None
        }
    }

    pub fn to_hex(&self) -> String {
        hex::encode(self.0)
    }

    pub fn as_bytes(&self) -> &[u8; 8] {
        &self.0
    }
}

impl fmt::Display for PeerID {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_hex())
    }
}

/// Chat message structure
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub sender_id: PeerID,
    pub sender_nickname: String,
    pub content: String,
    pub timestamp: u64,
    pub is_private: bool,
    pub recipient_id: Option<PeerID>,
}

/// Peer information
#[derive(Debug, Clone)]
pub struct PeerInfo {
    pub peer_id: PeerID,
    pub nickname: String,
    pub is_connected: bool,
    pub noise_public_key: Option<[u8; 32]>,
    pub signing_public_key: Option<[u8; 32]>,
    pub last_seen: std::time::SystemTime,
}

/// Channel information
#[derive(Debug, Clone)]
pub struct Channel {
    pub name: String,
    pub password_hash: Option<Vec<u8>>,
    pub owner: Option<PeerID>,
    pub members: Vec<PeerID>,
}

impl Channel {
    pub fn public() -> Self {
        Channel {
            name: "#public".to_string(),
            password_hash: None,
            owner: None,
            members: Vec::new(),
        }
    }
}
