//! Unified packet processing with deduplication
//! 
//! This module provides a single entry point for all received BLE packets,
//! matching the iOS architecture where both write callbacks and notification
//! listeners call a shared `handleReceivedPacket()` function.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::RwLock;
use tracing::{debug, warn, info};

use crate::protocol::{BitchatPacket, MessageType, AnnouncementPacket};
use crate::types::PeerID;

/// Maximum number of message IDs to track for deduplication
const MAX_DEDUP_ENTRIES: usize = 10_000;

/// Time-to-live for deduplication entries (5 minutes, matching iOS)
const DEDUP_TTL: Duration = Duration::from_secs(5 * 60);

/// Entry in the deduplication cache with timestamp
#[derive(Debug, Clone)]
struct DedupEntry {
    message_id: String,
    timestamp: SystemTime,
}

/// Message deduplicator - tracks recently seen messages to prevent duplicates
/// Matches iOS MessageDeduplicator.swift implementation
pub struct MessageDeduplicator {
    /// Set of recent message IDs (for fast lookup)
    seen_messages: HashSet<String>,
    /// Queue of entries for TTL-based expiration (oldest first)
    entry_queue: Vec<DedupEntry>,
}

impl MessageDeduplicator {
    pub fn new() -> Self {
        Self {
            seen_messages: HashSet::new(),
            entry_queue: Vec::new(),
        }
    }
    
    /// Check if a message is a duplicate
    /// Message ID format: "{sender_id_hex}-{timestamp}-{packet_type}"
    pub fn is_duplicate(&mut self, sender_id: [u8; 8], timestamp: u64, packet_type: u8) -> bool {
        // Clean up expired entries first
        self.cleanup_expired();
        
        // Generate message ID (matching iOS format)
        let message_id = format!("{}-{}-{}", 
            PeerID(sender_id), 
            timestamp, 
            packet_type
        );
        
        // Check if we've seen this message
        if self.seen_messages.contains(&message_id) {
            debug!("🔄 Duplicate message detected: {}", message_id);
            return true;
        }
        
        // Not a duplicate - add to tracking
        self.add_message(message_id);
        false
    }
    
    /// Add a new message to tracking
    fn add_message(&mut self, message_id: String) {
        // If we're at capacity, remove oldest entry
        if self.seen_messages.len() >= MAX_DEDUP_ENTRIES {
            if let Some(oldest) = self.entry_queue.first() {
                debug!("🗑️ Dedup cache at capacity ({}), removing oldest entry", MAX_DEDUP_ENTRIES);
                self.seen_messages.remove(&oldest.message_id);
                self.entry_queue.remove(0);
            }
        }
        
        // Add new entry
        let entry = DedupEntry {
            message_id: message_id.clone(),
            timestamp: SystemTime::now(),
        };
        
        self.seen_messages.insert(message_id);
        self.entry_queue.push(entry);
    }
    
    /// Remove expired entries (older than DEDUP_TTL)
    fn cleanup_expired(&mut self) {
        let now = SystemTime::now();
        
        // Remove expired entries from the front of the queue
        let mut removed_count = 0;
        while let Some(entry) = self.entry_queue.first() {
            if let Ok(age) = now.duration_since(entry.timestamp) {
                if age > DEDUP_TTL {
                    self.seen_messages.remove(&entry.message_id);
                    self.entry_queue.remove(0);
                    removed_count += 1;
                } else {
                    // Queue is ordered by time, so stop when we hit a non-expired entry
                    break;
                }
            } else {
                // Clock went backwards? Remove this entry
                self.seen_messages.remove(&entry.message_id);
                self.entry_queue.remove(0);
                removed_count += 1;
            }
        }
        
        if removed_count > 0 {
            debug!("🧹 Cleaned up {} expired dedup entries (TTL: {:?})", removed_count, DEDUP_TTL);
        }
    }
    
    /// Get current cache size
    pub fn size(&self) -> usize {
        self.seen_messages.len()
    }
}

/// Shared packet processor state
pub struct PacketProcessor {
    deduplicator: Arc<RwLock<MessageDeduplicator>>,
    peer_nicknames: Arc<RwLock<HashMap<PeerID, String>>>,
    my_peer_id: PeerID,
}

impl PacketProcessor {
    pub fn new(my_peer_id: PeerID) -> Self {
        Self {
            deduplicator: Arc::new(RwLock::new(MessageDeduplicator::new())),
            peer_nicknames: Arc::new(RwLock::new(HashMap::new())),
            my_peer_id,
        }
    }
    
    /// Process a received packet (from either write callback or notification)
    /// This is the single entry point for all BLE packets, matching iOS handleReceivedPacket()
    pub async fn process_received_packet(
        &self,
        packet_bytes: &[u8],
        source: &str, // "write" or "notification" for debugging
        ble_tx: &tokio::sync::mpsc::UnboundedSender<String>,
    ) -> Result<(), anyhow::Error> {
        debug!("📨 Processing packet from {} ({} bytes)", source, packet_bytes.len());
        
        // Decode packet
        let packet = BitchatPacket::decode(packet_bytes)?;
        
        // Check for duplicate FIRST (matching iOS)
        let is_dup = self.deduplicator.write().await.is_duplicate(
            packet.sender_id,
            packet.timestamp,
            packet.msg_type,
        );
        
        if is_dup {
            debug!("🔄 Skipping duplicate packet from {}", source);
            return Ok(());
        }
        
        let msg_type = MessageType::from_u8(packet.msg_type)
            .map(|t| format!("{:?}", t))
            .unwrap_or_else(|| format!("Unknown({})", packet.msg_type));
        
        debug!("📬 Processing {} packet (payload: {} bytes)", msg_type, packet.payload.len());
        
        // Handle different message types
        match packet.msg_type {
            0x01 => { // Announce
                self.handle_announce(&packet, ble_tx).await?;
            }
            0x02 => { // Message
                self.handle_message(&packet, ble_tx).await?;
            }
            _ => {
                debug!("Unknown packet type {} with {} byte payload", packet.msg_type, packet.payload.len());
                let msg = format!("📬 {} from {}", msg_type, PeerID(packet.sender_id));
                let _ = ble_tx.send(msg);
            }
        }
        
        Ok(())
    }
    
    /// Handle announce packet
    async fn handle_announce(
        &self,
        packet: &BitchatPacket,
        ble_tx: &tokio::sync::mpsc::UnboundedSender<String>,
    ) -> Result<(), anyhow::Error> {
        let announce = AnnouncementPacket::decode(&packet.payload)?;
        let sender_peer_id = PeerID(packet.sender_id);
        
        debug!("👤 Peer {} announced as: {}", sender_peer_id, announce.nickname);
        
        // Verify signature if present
        if packet.signature.is_some() {
            match crate::crypto::verify_signature(&packet, &announce.signing_public_key) {
                Ok(_) => {
                    debug!("✅ Verified ANNOUNCE signature");
                }
                Err(e) => {
                    warn!("⚠️ ANNOUNCE signature verification FAILED: {}", e);
                }
            }
        } else {
            warn!("⚠️ ANNOUNCE has no signature (flags: 0x{:02x})", packet.flags);
        }
        
        // Store nickname for this peer
        self.peer_nicknames.write().await.insert(sender_peer_id, announce.nickname.clone());
        
        // Send to UI with [peer_id:hex] tag for mapping (will be filtered in main.rs)
        let msg = format!("[peer_id:{}]: 👤 {} joined", sender_peer_id, announce.nickname);
        let _ = ble_tx.send(msg);
        
        Ok(())
    }
    
    /// Handle message packet
    async fn handle_message(
        &self,
        packet: &BitchatPacket,
        ble_tx: &tokio::sync::mpsc::UnboundedSender<String>,
    ) -> Result<(), anyhow::Error> {
        let sender_peer_id = PeerID(packet.sender_id);
        
        // Skip messages from ourselves
        if sender_peer_id == self.my_peer_id {
            debug!("Skipping our own message echoed back");
            return Ok(());
        }
        
        // Decode as UTF-8 text
        if let Ok(text) = String::from_utf8(packet.payload.clone()) {
            // Look up nickname for this sender
            let nickname = self.peer_nicknames.read().await
                .get(&sender_peer_id)
                .cloned()
                .unwrap_or_else(|| format!("{}", sender_peer_id));
            
            info!("💬 Message from {}: {}", nickname, text);
            
            // Send to UI with [peer_id:hex] tag and just the message text
            // Format: [peer_id:hex]: nickname: message
            let msg = format!("[peer_id:{}]: {}: {}", sender_peer_id, nickname, text);
            let _ = ble_tx.send(msg);
        } else {
            warn!("Failed to decode message payload as UTF-8");
        }
        
        Ok(())
    }
    
    /// Get deduplicator stats
    pub async fn dedup_stats(&self) -> usize {
        self.deduplicator.read().await.size()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    
    #[test]
    fn test_message_deduplicator() {
        let mut dedup = MessageDeduplicator::new();
        
        let sender_id = [0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08];
        let timestamp = 1234567890;
        let packet_type = 0x02;
        
        // First message should not be a duplicate
        assert!(!dedup.is_duplicate(sender_id, timestamp, packet_type));
        
        // Same message should be a duplicate
        assert!(dedup.is_duplicate(sender_id, timestamp, packet_type));
        
        // Different timestamp should not be a duplicate
        assert!(!dedup.is_duplicate(sender_id, timestamp + 1, packet_type));
        
        // Different sender should not be a duplicate
        let sender_id2 = [0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x01];
        assert!(!dedup.is_duplicate(sender_id2, timestamp, packet_type));
    }
    
    #[test]
    fn test_dedup_capacity_limit() {
        let mut dedup = MessageDeduplicator::new();
        
        // Add MAX_DEDUP_ENTRIES + 100 messages
        for i in 0..(MAX_DEDUP_ENTRIES + 100) {
            let sender_id = [(i & 0xFF) as u8; 8];
            let timestamp = i as u64;
            dedup.is_duplicate(sender_id, timestamp, 0x02);
        }
        
        // Should not exceed max capacity
        assert!(dedup.size() <= MAX_DEDUP_ENTRIES);
    }
}
