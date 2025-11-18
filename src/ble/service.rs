use btleplug::api::{Peripheral as _, WriteType};
use btleplug::platform::Peripheral;
use std::sync::Arc;
use tokio::sync::{mpsc, RwLock};
use tracing::{debug, error, info, warn};
use anyhow::{Result, Context};

use crate::protocol::{BitchatPacket, MessageType, AnnouncementPacket};
use crate::types::PeerID;
use super::{CHARACTERISTIC_UUID, DEFAULT_MTU, HEADER_OVERHEAD};

/// BLE Service manages connections and message transmission
pub struct BLEService {
    /// My peer identity
    my_peer_id: PeerID,
    
    /// My nickname
    nickname: String,
    
    /// Connected peripherals
    peripherals: Arc<RwLock<Vec<Peripheral>>>,
    
    /// Channel for incoming packets
    incoming_packets: mpsc::UnboundedReceiver<(PeerID, BitchatPacket)>,
    incoming_sender: mpsc::UnboundedSender<(PeerID, BitchatPacket)>,
    
    /// Maximum transmission unit
    mtu: usize,
}

impl BLEService {
    /// Create a new BLE service
    pub fn new(my_peer_id: PeerID, nickname: String) -> Self {
        let (incoming_sender, incoming_packets) = mpsc::unbounded_channel();
        
        BLEService {
            my_peer_id,
            nickname,
            peripherals: Arc::new(RwLock::new(Vec::new())),
            incoming_packets,
            incoming_sender,
            mtu: DEFAULT_MTU,
        }
    }
    
    /// Add a connected peripheral
    pub async fn add_peripheral(&self, peripheral: Peripheral) {
        let mut peripherals = self.peripherals.write().await;
        info!("➕ Added peripheral: {}", peripheral.address());
        peripherals.push(peripheral);
    }
    
    /// Get number of connected peripherals
    pub async fn connection_count(&self) -> usize {
        self.peripherals.read().await.len()
    }
    
    /// Send a packet to all connected peripherals
    pub async fn broadcast_packet(&self, packet: &BitchatPacket) -> Result<()> {
        let data = packet.encode()
            .context("Failed to encode packet")?;
        
        if data.len() > self.mtu {
            warn!("⚠️  Packet size {} exceeds MTU {}, fragmentation needed", 
                  data.len(), self.mtu);
            // TODO: Implement fragmentation
            return Ok(());
        }
        
        let peripherals = self.peripherals.read().await;
        
        if peripherals.is_empty() {
            warn!("⚠️  No peripherals connected, cannot broadcast");
            return Ok(());
        }
        
        debug!("📤 Broadcasting packet to {} peripheral(s)", peripherals.len());
        
        for peripheral in peripherals.iter() {
            match self.send_to_peripheral(peripheral, &data).await {
                Ok(_) => debug!("  ✅ Sent to {}", peripheral.address()),
                Err(e) => error!("  ❌ Failed to send to {}: {}", peripheral.address(), e),
            }
        }
        
        Ok(())
    }
    
    /// Send data to a specific peripheral
    async fn send_to_peripheral(&self, peripheral: &Peripheral, data: &[u8]) -> Result<()> {
        let characteristics = peripheral.characteristics();
        let char = characteristics
            .iter()
            .find(|c| c.uuid == CHARACTERISTIC_UUID)
            .context("Characteristic not found")?;
        
        peripheral.write(char, data, WriteType::WithoutResponse)
            .await
            .context("Write failed")?;
        
        Ok(())
    }
    
    /// Start listening for incoming notifications
    pub async fn start_notification_handler(&self, peripheral: Peripheral) {
        let sender = self.incoming_sender.clone();
        let addr = peripheral.address();
        
        tokio::spawn(async move {
            let mut notification_stream = match peripheral.notifications().await {
                Ok(stream) => stream,
                Err(e) => {
                    error!("❌ Failed to get notification stream from {}: {}", addr, e);
                    return;
                }
            };
            
            info!("🎧 Listening for notifications from {}", addr);
            
            use futures::stream::StreamExt;
            while let Some(notification) = notification_stream.next().await {
                debug!("📥 Received {} bytes from {}", notification.value.len(), addr);
                
                // Try to decode the packet
                match BitchatPacket::decode(&notification.value) {
                    Ok(packet) => {
                        let sender_id = PeerID(packet.sender_id);
                        debug!("  📦 Decoded packet type: 0x{:02x} from {}", 
                               packet.msg_type, sender_id);
                        
                        if let Err(e) = sender.send((sender_id, packet)) {
                            error!("Failed to forward packet: {}", e);
                            break;
                        }
                    }
                    Err(e) => {
                        error!("  ❌ Failed to decode packet: {}", e);
                        // Log raw bytes for debugging
                        let hex = notification.value.iter()
                            .take(32)
                            .map(|b| format!("{:02x}", b))
                            .collect::<Vec<_>>()
                            .join(" ");
                        debug!("  Raw data (first 32 bytes): {}", hex);
                    }
                }
            }
            
            info!("🔇 Notification stream ended for {}", addr);
        });
    }
    
    /// Receive the next incoming packet
    pub async fn receive_packet(&mut self) -> Option<(PeerID, BitchatPacket)> {
        self.incoming_packets.recv().await
    }
    
    /// Send an announce packet
    pub async fn send_announce(&self, noise_public_key: [u8; 32], signing_public_key: [u8; 32]) -> Result<()> {
        info!("📢 Sending announce packet for '{}'", self.nickname);
        
        // Create announcement packet with TLV encoding
        let announcement = AnnouncementPacket {
            nickname: self.nickname.clone(),
            noise_public_key,
            signing_public_key,
            direct_neighbors: Vec::new(), // TODO: Track neighbors
        };
        
        let payload = announcement.encode()
            .context("Failed to encode announcement")?;
        
        let packet = BitchatPacket::new(
            MessageType::Announce,
            self.my_peer_id.clone(),
            payload,
            7, // TTL
        );
        
        self.broadcast_packet(&packet).await?;
        
        Ok(())
    }
    
    /// Send a public message
    pub async fn send_public_message(&self, content: &str) -> Result<()> {
        info!("💬 Sending public message: {}", content);
        
        let payload = content.as_bytes().to_vec();
        
        let packet = BitchatPacket::new(
            MessageType::Message,
            self.my_peer_id.clone(),
            payload,
            7, // TTL
        );
        
        self.broadcast_packet(&packet).await?;
        
        Ok(())
    }
    
    /// Get my peer ID
    pub fn my_peer_id(&self) -> &PeerID {
        &self.my_peer_id
    }
    
    /// Get my nickname
    pub fn nickname(&self) -> &str {
        &self.nickname
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    
    #[test]
    fn test_service_creation() {
        let peer_id = PeerID([1, 2, 3, 4, 5, 6, 7, 8]);
        let service = BLEService::new(peer_id, "TestUser".to_string());
        
        assert_eq!(service.nickname(), "TestUser");
        assert_eq!(service.my_peer_id().0, [1, 2, 3, 4, 5, 6, 7, 8]);
    }
}
