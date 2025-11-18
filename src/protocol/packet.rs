use crate::types::PeerID;
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};
use thiserror::Error;

#[derive(Error, Debug)]
pub enum ProtocolError {
    #[error("Invalid packet format: {0}")]
    InvalidFormat(String),
    #[error("Packet too large: {0} bytes")]
    PacketTooLarge(usize),
    #[error("Serialization error: {0}")]
    Serialization(String),
}

/// Message types in the Bitchat protocol
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum MessageType {
    Announce = 0x01,
    Message = 0x02,
    Leave = 0x03,
    NoiseHandshake = 0x10,
    NoiseEncrypted = 0x11,
    Fragment = 0x20,
    RequestSync = 0x21,        // GCS filter-based sync request
    FileTransfer = 0x22,
}

impl MessageType {
    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            0x01 => Some(MessageType::Announce),
            0x02 => Some(MessageType::Message),
            0x03 => Some(MessageType::Leave),
            0x10 => Some(MessageType::NoiseHandshake),
            0x11 => Some(MessageType::NoiseEncrypted),
            0x20 => Some(MessageType::Fragment),
            0x21 => Some(MessageType::RequestSync),
            0x22 => Some(MessageType::FileTransfer),
            _ => None,
        }
    }
}

/// Bitchat binary packet structure
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BitchatPacket {
    pub version: u8,
    pub msg_type: u8,
    pub ttl: u8,
    pub timestamp: u64,
    pub flags: u8,
    pub sender_id: [u8; 8],
    pub recipient_id: Option<[u8; 8]>,
    pub payload: Vec<u8>,
    // Use Vec for signature to avoid serde issues with large arrays
    #[serde(serialize_with = "serialize_signature", deserialize_with = "deserialize_signature")]
    pub signature: Option<[u8; 64]>,
    pub route: Option<Vec<[u8; 8]>>,
}

// Custom serialization for signature
fn serialize_signature<S>(sig: &Option<[u8; 64]>, serializer: S) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    match sig {
        Some(arr) => serializer.serialize_some(&arr[..]),
        None => serializer.serialize_none(),
    }
}

fn deserialize_signature<'de, D>(deserializer: D) -> Result<Option<[u8; 64]>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let opt: Option<Vec<u8>> = Option::deserialize(deserializer)?;
    match opt {
        Some(vec) if vec.len() == 64 => {
            let mut arr = [0u8; 64];
            arr.copy_from_slice(&vec);
            Ok(Some(arr))
        }
        Some(_) => Err(serde::de::Error::custom("signature must be 64 bytes")),
        None => Ok(None),
    }
}

// Flag bits
const FLAG_HAS_RECIPIENT: u8 = 0x01;
const FLAG_HAS_SIGNATURE: u8 = 0x02;
const FLAG_HAS_ROUTE: u8 = 0x04;

impl BitchatPacket {
    pub fn new(
        msg_type: MessageType,
        sender_id: PeerID,
        payload: Vec<u8>,
        ttl: u8,
    ) -> Self {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;

        BitchatPacket {
            version: 1,
            msg_type: msg_type as u8,
            ttl,
            timestamp,
            flags: 0,
            sender_id: *sender_id.as_bytes(),
            recipient_id: None,
            payload,
            signature: None,
            route: None,
        }
    }

    /// Encode packet to binary format
    pub fn encode(&self) -> Result<Vec<u8>, ProtocolError> {
        let mut buf = Vec::with_capacity(512);

        // Fixed header (14 bytes for v1)
        buf.push(self.version);
        buf.push(self.msg_type);
        buf.push(self.ttl);
        buf.extend_from_slice(&self.timestamp.to_be_bytes());
        buf.push(self.flags);

        // Payload length (u16 for v1)
        let payload_len = self.payload.len() as u16;
        tracing::debug!("📦 Encoding: payload_len={} (0x{:04x}) in wire format (bytes 12-13)", payload_len, payload_len);
        buf.extend_from_slice(&payload_len.to_be_bytes());

        // Variable fields
        buf.extend_from_slice(&self.sender_id);

        if let Some(recipient) = &self.recipient_id {
            buf.extend_from_slice(recipient);
        }

        // NOTE: v1.4.4 does NOT support route field - skipping route encoding for compatibility

        buf.extend_from_slice(&self.payload);

        if let Some(sig) = &self.signature {
            buf.extend_from_slice(sig);
        }

        Ok(buf)
    }

    /// Decode packet from binary format
    pub fn decode(data: &[u8]) -> Result<Self, ProtocolError> {
        if data.len() < 14 {
            return Err(ProtocolError::InvalidFormat(
                "Packet too short for header".to_string(),
            ));
        }

        let version = data[0];
        let msg_type = data[1];
        let ttl = data[2];
        let timestamp = u64::from_be_bytes(data[3..11].try_into().unwrap());
        let flags = data[11];
        let payload_len = u16::from_be_bytes(data[12..14].try_into().unwrap()) as usize;

        let mut offset = 14;

        // Sender ID
        if offset + 8 > data.len() {
            return Err(ProtocolError::InvalidFormat("Missing sender ID".to_string()));
        }
        let mut sender_id = [0u8; 8];
        sender_id.copy_from_slice(&data[offset..offset + 8]);
        offset += 8;

        // Recipient ID (optional)
        let recipient_id = if flags & FLAG_HAS_RECIPIENT != 0 {
            if offset + 8 > data.len() {
                return Err(ProtocolError::InvalidFormat(
                    "Missing recipient ID".to_string(),
                ));
            }
            let mut recipient = [0u8; 8];
            recipient.copy_from_slice(&data[offset..offset + 8]);
            offset += 8;
            Some(recipient)
        } else {
            None
        };

        // NOTE: v1.4.4 does NOT support route field - always set route to None for compatibility

        // Payload
        if offset + payload_len > data.len() {
            return Err(ProtocolError::InvalidFormat("Missing payload".to_string()));
        }
        let payload = data[offset..offset + payload_len].to_vec();
        offset += payload_len;

        // Signature (optional)
        let signature = if flags & FLAG_HAS_SIGNATURE != 0 {
            if offset + 64 > data.len() {
                return Err(ProtocolError::InvalidFormat("Missing signature".to_string()));
            }
            let mut sig = [0u8; 64];
            sig.copy_from_slice(&data[offset..offset + 64]);
            offset += 64;
            Some(sig)
        } else {
            None
        };

        Ok(BitchatPacket {
            version,
            msg_type,
            ttl,
            timestamp,
            flags,
            sender_id,
            recipient_id,
            payload,
            signature,
            route: None, // v1.4.4 compatibility - no route support
        })
    }

    /// Set recipient and update flags
    pub fn set_recipient(&mut self, recipient: PeerID) {
        self.recipient_id = Some(*recipient.as_bytes());
        self.flags |= FLAG_HAS_RECIPIENT;
    }

    /// Set signature and update flags
    pub fn set_signature(&mut self, signature: [u8; 64]) {
        self.signature = Some(signature);
        self.flags |= FLAG_HAS_SIGNATURE;
    }

    /// Decrement TTL for relay
    pub fn decrement_ttl(&mut self) -> bool {
        if self.ttl > 0 {
            self.ttl -= 1;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_packet_encode_decode() {
        let peer_id = PeerID([1, 2, 3, 4, 5, 6, 7, 8]);
        let payload = b"Hello, World!".to_vec();
        
        let packet = BitchatPacket::new(
            MessageType::Message,
            peer_id,
            payload.clone(),
            7,
        );

        let encoded = packet.encode().unwrap();
        let decoded = BitchatPacket::decode(&encoded).unwrap();

        assert_eq!(decoded.version, 1);
        assert_eq!(decoded.msg_type, MessageType::Message as u8);
        assert_eq!(decoded.ttl, 7);
        assert_eq!(decoded.sender_id, [1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(decoded.payload, payload);
    }

    #[test]
    fn test_ttl_decrement() {
        let peer_id = PeerID([1, 2, 3, 4, 5, 6, 7, 8]);
        let mut packet = BitchatPacket::new(
            MessageType::Message,
            peer_id,
            vec![],
            3,
        );

        assert!(packet.decrement_ttl());
        assert_eq!(packet.ttl, 2);
        
        assert!(packet.decrement_ttl());
        assert_eq!(packet.ttl, 1);
        
        assert!(packet.decrement_ttl());
        assert_eq!(packet.ttl, 0);
        
        assert!(!packet.decrement_ttl());
        assert_eq!(packet.ttl, 0);
    }
}
