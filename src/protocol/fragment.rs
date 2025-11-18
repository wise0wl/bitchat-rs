use std::collections::HashMap;
use std::time::{SystemTime, Duration};
use crate::protocol::BitchatPacket;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum FragmentError {
    #[error("Invalid fragment header")]
    InvalidHeader,
    #[error("Fragment index out of bounds: {0}/{1}")]
    IndexOutOfBounds(u16, u16),
    #[error("Fragment timeout")]
    Timeout,
}

/// Key for identifying fragment sets
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct FragmentKey {
    sender_id: u64,
    fragment_id: u64,
}

/// Fragment metadata and storage
struct FragmentSet {
    original_type: u8,
    total_fragments: u16,
    received_fragments: HashMap<u16, Vec<u8>>,
    timestamp: SystemTime,
}

/// Assembles fragmented packets back into complete packets
pub struct FragmentAssembler {
    fragments: HashMap<FragmentKey, FragmentSet>,
    timeout: Duration,
}

impl FragmentAssembler {
    pub fn new() -> Self {
        FragmentAssembler {
            fragments: HashMap::new(),
            timeout: Duration::from_secs(30),
        }
    }

    /// Process a fragment packet
    /// Returns Some(BitchatPacket) if reassembly is complete
    pub fn process_fragment(&mut self, packet: &BitchatPacket) -> Result<Option<BitchatPacket>, FragmentError> {
        if packet.payload.len() < 13 {
            return Err(FragmentError::InvalidHeader);
        }

        // Parse fragment header: fragment_id(8) + index(2) + total(2) + original_type(1) + data
        let fragment_id = u64::from_be_bytes(packet.payload[0..8].try_into().unwrap());
        let index = u16::from_be_bytes(packet.payload[8..10].try_into().unwrap());
        let total = u16::from_be_bytes(packet.payload[10..12].try_into().unwrap());
        let original_type = packet.payload[12];
        let fragment_data = packet.payload[13..].to_vec();

        if index >= total {
            return Err(FragmentError::IndexOutOfBounds(index, total));
        }

        // Create key from sender ID
        let sender_u64 = u64::from_be_bytes(packet.sender_id);
        let key = FragmentKey {
            sender_id: sender_u64,
            fragment_id,
        };

        // Get or create fragment set
        let fragment_set = self.fragments.entry(key.clone()).or_insert_with(|| {
            FragmentSet {
                original_type,
                total_fragments: total,
                received_fragments: HashMap::new(),
                timestamp: SystemTime::now(),
            }
        });

        // Store this fragment
        fragment_set.received_fragments.insert(index, fragment_data);

        // Check if reassembly is complete
        if fragment_set.received_fragments.len() == total as usize {
            // Reassemble in order
            let mut reassembled = Vec::new();
            for i in 0..total {
                if let Some(data) = fragment_set.received_fragments.get(&i) {
                    reassembled.extend_from_slice(data);
                } else {
                    return Ok(None); // Still missing fragments
                }
            }

            // Create reassembled packet
            let reassembled_packet = BitchatPacket {
                version: packet.version,
                msg_type: original_type,
                ttl: packet.ttl,
                timestamp: packet.timestamp,
                flags: packet.flags,
                sender_id: packet.sender_id,
                recipient_id: packet.recipient_id,
                payload: reassembled,
                signature: packet.signature,
                route: packet.route.clone(),
            };

            // Clean up this fragment set
            self.fragments.remove(&key);

            Ok(Some(reassembled_packet))
        } else {
            Ok(None)
        }
    }

    /// Clean up timed-out fragments
    pub fn cleanup_expired(&mut self) {
        let now = SystemTime::now();
        self.fragments.retain(|_, fragment_set| {
            now.duration_since(fragment_set.timestamp)
                .map(|d| d < self.timeout)
                .unwrap_or(false)
        });
    }
}

/// Fragment a large packet into multiple smaller packets
pub fn fragment_packet(packet: &BitchatPacket, max_chunk_size: usize) -> Vec<BitchatPacket> {
    // Generate fragment ID from timestamp
    let fragment_id = packet.timestamp;
    
    let payload_size = packet.payload.len();
    let fragments_needed = (payload_size + max_chunk_size - 1) / max_chunk_size;
    
    let mut fragments = Vec::new();
    
    for i in 0..fragments_needed {
        let start = i * max_chunk_size;
        let end = std::cmp::min(start + max_chunk_size, payload_size);
        let chunk = &packet.payload[start..end];
        
        // Build fragment payload: fragment_id(8) + index(2) + total(2) + original_type(1) + data
        let mut fragment_payload = Vec::with_capacity(13 + chunk.len());
        fragment_payload.extend_from_slice(&fragment_id.to_be_bytes());
        fragment_payload.extend_from_slice(&(i as u16).to_be_bytes());
        fragment_payload.extend_from_slice(&(fragments_needed as u16).to_be_bytes());
        fragment_payload.push(packet.msg_type);
        fragment_payload.extend_from_slice(chunk);
        
        let fragment = BitchatPacket {
            version: packet.version,
            msg_type: 0x20, // Fragment type
            ttl: packet.ttl,
            timestamp: packet.timestamp,
            flags: packet.flags,
            sender_id: packet.sender_id,
            recipient_id: packet.recipient_id,
            payload: fragment_payload,
            signature: packet.signature,
            route: packet.route.clone(),
        };
        
        fragments.push(fragment);
    }
    
    fragments
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::PeerID;
    use crate::protocol::MessageType;

    #[test]
    fn test_fragmentation_and_reassembly() {
        let peer_id = PeerID([1, 2, 3, 4, 5, 6, 7, 8]);
        let large_payload = vec![0xAB; 2000]; // 2KB payload
        
        let packet = BitchatPacket::new(
            MessageType::Message,
            peer_id,
            large_payload.clone(),
            7,
        );

        // Fragment into 512-byte chunks
        let fragments = fragment_packet(&packet, 512);
        assert!(fragments.len() > 1);

        // Reassemble
        let mut assembler = FragmentAssembler::new();
        let mut reassembled = None;
        
        for fragment in fragments {
            if let Some(p) = assembler.process_fragment(&fragment).unwrap() {
                reassembled = Some(p);
                break;
            }
        }

        assert!(reassembled.is_some());
        let reassembled = reassembled.unwrap();
        assert_eq!(reassembled.payload, large_payload);
        assert_eq!(reassembled.msg_type, MessageType::Message as u8);
    }
}
