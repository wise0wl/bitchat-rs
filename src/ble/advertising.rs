/// BLE Advertising (Peripheral mode)
/// 
/// Platform support:
/// - macOS: CoreBluetooth via Objective-C bridge
/// - Linux: BlueZ via bluer crate (future)
/// - Windows: WinRT (future)

use anyhow::Result;
use tracing::{debug, info, warn};
use std::sync::Arc;
use tokio::sync::mpsc::UnboundedSender;

use super::bridge::PeripheralManager;
use super::{SERVICE_UUID_STR, SERVICE_UUID_TESTNET, SERVICE_UUID_MAINNET, CHARACTERISTIC_UUID_STR};
use super::packet_processor::PacketProcessor;
use crate::protocol;
use crate::types::PeerID;
use crate::crypto::SigningKeyPair;

/// Start advertising the Bitchat service and return the PeripheralManager
/// The manager can be used to send notifications to connected centrals
pub async fn advertise_bitchat_service(
    ble_tx: UnboundedSender<String>,
    nickname: String,
    peer_id: PeerID,
    noise_public_key: [u8; 32],
    signing_keypair: Arc<SigningKeyPair>,
    packet_processor: Arc<PacketProcessor>,
) -> Result<Arc<PeripheralManager>> {
    debug!("📡 Initializing BLE advertising...");
    
    let manager = Arc::new(PeripheralManager::new()?);
    debug!("✅ PeripheralManager created");
    
    let manager_clone = manager.clone();
    
    // Add our service with the characteristic
    manager.add_service(SERVICE_UUID_STR, CHARACTERISTIC_UUID_STR).await?;
    debug!("✅ Service added");
    
    // Set up write callback to receive messages from iOS
    // Use shared packet processor (matching iOS architecture)
    let ble_tx_clone = ble_tx.clone();
    let processor_clone = packet_processor.clone();
    manager.set_write_callback(Arc::new(move |data: Vec<u8>| {
        debug!("📨 Received {} bytes via write callback", data.len());
        
        // Process via shared packet processor (deduplication happens here)
        // Use Handle::current() since we're in a sync callback but need to spawn async task
        let ble_tx = ble_tx_clone.clone();
        let processor = processor_clone.clone();
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                if let Err(e) = processor.process_received_packet(&data, "write", &ble_tx).await {
                    warn!("Failed to process write packet: {}", e);
                }
            });
        } else {
            warn!("⚠️  No tokio runtime available in write callback");
        }
    })).await?;
    debug!("✅ Write callback registered");
    
    // Set up subscription callback to send ANNOUNCE when iOS subscribes
    let ble_tx_for_sub = ble_tx.clone();
    let manager_for_sub = manager.clone();
    let nickname_clone = nickname.clone();
    let signing_keypair_clone = signing_keypair.clone();
    manager.set_subscription_callback(Arc::new(move |_central_id: Vec<u8>| {
        info!("📱 Central subscribed to our characteristic!");
        let _ = ble_tx_for_sub.send("📱 Peer subscribed to us".to_string());
        
        let signing_public_key = signing_keypair_clone.public_key();
        
        // Send ANNOUNCE notification to the subscribed central
        let announce = protocol::AnnouncementPacket {
            nickname: nickname_clone.clone(),
            noise_public_key,
            signing_public_key,
            direct_neighbors: vec![],
        };
        
        tracing::debug!("🔍 Creating ANNOUNCE: nickname='{}', noise_key FULL={:02x?}, signing_key FULL={:02x?}", 
            announce.nickname, noise_public_key, signing_public_key);
        
        match announce.encode() {
            Ok(announce_payload) => {
                let mut packet = protocol::BitchatPacket::new(
                    protocol::MessageType::Announce,
                    peer_id,
                    announce_payload,
                    7,
                );
                
                // Sign the packet (required by iOS)
                if let Err(e) = signing_keypair_clone.sign_packet(&mut packet) {
                    tracing::error!("Failed to sign ANNOUNCE packet: {}", e);
                    return;
                }
                tracing::debug!("✍️ Signed ANNOUNCE packet with Ed25519 signature");
                
                match packet.encode() {
                    Ok(packet_bytes) => {
                        debug!("📢 Sending ANNOUNCE notification ({} bytes) to subscribed central", packet_bytes.len());
                        tracing::debug!("📦 COMPLETE ANNOUNCE packet bytes: {:02x?}", packet_bytes);
                        tracing::debug!("📦 ANNOUNCE packet bytes (first 40): {:02x?}", &packet_bytes[..packet_bytes.len().min(40)]);
                        tracing::debug!("📦 ANNOUNCE peer_id: {:02x?}", peer_id.as_bytes());
                        
                        // Send the notification using blocking API (safe in callback context)
                        if let Err(e) = manager_for_sub.send_notification_blocking(
                            CHARACTERISTIC_UUID_STR,
                            &packet_bytes
                        ) {
                            tracing::error!("Failed to send ANNOUNCE notification: {}", e);
                        } else {
                            tracing::debug!("✅ Sent ANNOUNCE notification successfully");
                        }
                    }
                    Err(e) => {
                        warn!("Failed to encode ANNOUNCE packet: {}", e);
                    }
                }
            }
            Err(e) => {
                warn!("Failed to encode announcement: {}", e);
            }
        }
    })).await?;
    debug!("✅ Subscription callback registered");
    
    // Start advertising
    manager.start_advertising(SERVICE_UUID_STR, "Bitchat").await?;
    
    info!("✅ BLE advertising active as 'Bitchat' with service {}", SERVICE_UUID_STR);
    debug!("🎯 Awaiting connections from iOS Central...");
    
    // Spawn monitoring task to keep advertising alive
    tokio::spawn(async move {
        let mut check_count = 0;
        loop {
            tokio::time::sleep(tokio::time::Duration::from_secs(10)).await;
            check_count += 1;
            if !manager_clone.is_advertising().await {
                warn!("⚠️  Advertising stopped, restarting...");
                if let Err(e) = manager_clone.start_advertising(SERVICE_UUID_STR, "Bitchat").await {
                    tracing::error!("Failed to restart advertising: {}", e);
                }
            } else {
                debug!("🟢 Still advertising (check #{})", check_count);
            }
        }
    });
    
    // Return the manager so callers can send notifications
    Ok(manager)
}

/// BLE Advertiser manages peripheral (server) mode
pub struct BLEAdvertiser {
    service_uuid: String,
    characteristic_uuid: String,
    manager: PeripheralManager,
}

impl BLEAdvertiser {
    /// Create a new advertiser
    pub fn new(testnet: bool) -> Result<Self> {
        let service_uuid = if testnet {
            SERVICE_UUID_TESTNET
        } else {
            SERVICE_UUID_MAINNET
        };
        
        let manager = PeripheralManager::new()?;
        
        Ok(BLEAdvertiser {
            service_uuid: service_uuid.to_string(),
            characteristic_uuid: CHARACTERISTIC_UUID_STR.to_string(),
            manager,
        })
    }
    
    /// Start advertising the Bitchat service
    pub async fn start_advertising(&self) -> Result<()> {
        debug!("🔊 Starting BLE advertising");
        
        // Add GATT service and characteristic
        self.manager.add_service(&self.service_uuid, &self.characteristic_uuid).await?;
        debug!("✅ Added GATT service: {}", self.service_uuid);
        
        // Start advertising
        self.manager.start_advertising(&self.service_uuid, "Bitchat").await?;
        debug!("✅ BLE advertising started");
        
        Ok(())
    }
    
    /// Stop advertising
    pub async fn stop_advertising(&self) -> Result<()> {
        self.manager.stop_advertising().await?;
        debug!("🔇 Stopped BLE advertising");
        Ok(())
    }
    
    /// Check if currently advertising
    pub async fn is_advertising(&self) -> bool {
        self.manager.is_advertising().await
    }
    
    /// Send notification to subscribed centrals
    pub async fn send_notification(&self, data: &[u8]) -> Result<()> {
        debug!("📤 Sending notification: {} bytes", data.len());
        self.manager.send_notification(&self.characteristic_uuid, data).await
    }
    
    /// Set callback for when centrals subscribe
    pub async fn on_subscription<F>(&self, callback: F) -> Result<()>
    where
        F: Fn(Vec<u8>) + Send + Sync + 'static,
    {
        use std::sync::Arc;
        self.manager.set_subscription_callback(Arc::new(callback)).await
    }
    
    /// Set callback for when centrals write data
    pub async fn on_write<F>(&self, callback: F) -> Result<()>
    where
        F: Fn(Vec<u8>) + Send + Sync + 'static,
    {
        use std::sync::Arc;
        self.manager.set_write_callback(Arc::new(callback)).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    
    #[tokio::test]
    async fn test_advertiser_creation() {
        let advertiser = BLEAdvertiser::new(false);
        assert!(advertiser.is_ok());
        
        if let Ok(adv) = advertiser {
            assert!(!adv.is_advertising().await);
        }
    }
    
    #[tokio::test]
    async fn test_advertiser_testnet() {
        let advertiser = BLEAdvertiser::new(true);
        assert!(advertiser.is_ok());
        
        if let Ok(adv) = advertiser {
            assert_eq!(adv.service_uuid, super::super::SERVICE_UUID_TESTNET);
        }
    }
}
