use btleplug::api::{Central, Manager as _, Peripheral as _, ScanFilter, WriteType};
use btleplug::platform::{Manager, Peripheral};
use std::time::Duration;
use tokio::time::timeout;
use tracing::{debug, info, warn};
use anyhow::{Result, Context};
use uuid::Uuid;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

use super::{SERVICE_UUID_STR, SERVICE_UUID, CHARACTERISTIC_UUID};
use super::packet_processor::PacketProcessor;
use crate::protocol::{BitchatPacket, MessageType, AnnouncementPacket};
use crate::types::PeerID;

/// Scan for existing Bitchat services
pub async fn scan_for_services(scan_timeout: Duration) -> Result<Vec<Peripheral>> {
    debug!("🔍 Scanning for Bitchat services (timeout: {:?})...", scan_timeout);
    
    // Get the Bluetooth adapter
    let manager = Manager::new().await?;
    let adapters = manager.adapters().await?;
    
    if adapters.is_empty() {
        warn!("⚠️  No Bluetooth adapters found");
        return Ok(Vec::new());
    }
    
    let adapter = adapters.into_iter().next().unwrap();
    debug!("📡 Using adapter: {:?}", adapter.adapter_info().await?);
    
    // Start scanning WITHOUT filter - on macOS/iOS, service UUIDs often aren't in advertisements
    // We'll filter after connecting to check for our service
    adapter.start_scan(ScanFilter::default()).await
        .context("Failed to start BLE scan")?;
    
    // Wait for the scan timeout
    debug!("⏳ Waiting for {:?} to discover services...", scan_timeout);
    tokio::time::sleep(scan_timeout).await;
    
    // Stop scanning and get discovered peripherals
    adapter.stop_scan().await?;
    
    let peripherals = adapter.peripherals().await?;
    debug!("🔍 Found {} total peripheral(s), checking for Bitchat service...", peripherals.len());
    
    // Check each peripheral to see if it has our service
    let mut bitchat_peripherals = Vec::new();
    for peripheral in peripherals {
        // Get basic properties
        if let Ok(Some(props)) = peripheral.properties().await {
            let name = props.local_name.unwrap_or_else(|| "Unknown".to_string());
            debug!("  🔎 Peripheral: {} ({}), services in advert: {:?}", 
                name, peripheral.address(), props.services);
            
            // Quick check: Service UUID in advertisement
            if props.services.contains(&SERVICE_UUID) {
                debug!("  📱 Found Bitchat: {} ({})", name, peripheral.address());
                bitchat_peripherals.push(peripheral);
                continue;
            }
            
            // Quick check: Device name contains "Bitchat" or "bitchat"
            if name.to_lowercase().contains("bitchat") {
                debug!("  🔎 Found device with 'Bitchat' in name: {}", name);
                debug!("  📱 Found Bitchat: {} ({})", name, peripheral.address());
                bitchat_peripherals.push(peripheral);
                continue;
            }
            
            // For now, skip deep inspection of other devices to avoid timeouts
            // TODO: Add optional deep scan mode that connects to all devices
        }
    }
    
    debug!("✅ Found {} Bitchat peripheral(s)", bitchat_peripherals.len());
    Ok(bitchat_peripherals)
}

/// Advertise a Bitchat service (peripheral mode)
/// Note: btleplug doesn't support peripheral mode on all platforms
/// This is a placeholder that will need platform-specific implementation
pub async fn advertise_service() -> Result<()> {
    warn!("⚠️  BLE peripheral (advertising) mode not yet implemented");
    warn!("    btleplug doesn't support peripheral role on macOS/Linux");
    warn!("    This will require platform-specific implementation:");
    warn!("    - macOS: CoreBluetooth CBPeripheralManager");
    warn!("    - Linux: BlueZ D-Bus API");
    warn!("    - Windows: Windows.Devices.Bluetooth.Advertisement");
    
    // TODO: Implement platform-specific advertising
    // For now, we'll only support central (scanning) role
    
    Ok(())
}

/// Connect to a discovered peripheral and verify it has our characteristic
pub async fn connect_to_peripheral(peripheral: &Peripheral) -> Result<()> {

    if !peripheral.is_connected().await? {
        debug!("🔗 Connecting to peripheral: {}", peripheral.address());

        // Connect with timeout
        timeout(Duration::from_secs(10), peripheral.connect())
            .await
            .context("Connection timeout")?
            .context("Failed to connect")?;
    } else {
        info!("🔗 Already connected to peripheral: {}", peripheral.address());
    }
        
    info!("✅ Connected to {}", peripheral.address());
    
    // Discover services
    peripheral.discover_services().await?;
    
    // Find our characteristic
    let characteristics = peripheral.characteristics();
    let our_char = characteristics
        .iter()
        .find(|c| c.uuid == CHARACTERISTIC_UUID)
        .context("Bitchat characteristic not found")?;
    
    debug!("✅ Found Bitchat characteristic: {}", our_char.uuid);
    
    // Subscribe to notifications
    peripheral.subscribe(our_char).await?;
    debug!("🔔 Subscribed to notifications");
    
    Ok(())
}

/// Send an announce packet to introduce ourselves to a peer
pub async fn send_announce(
    peripheral: &Peripheral,
    nickname: &str,
    peer_id: PeerID,
    noise_public_key: [u8; 32],
    signing_keypair: &crate::crypto::SigningKeyPair,
) -> Result<()> {
    let addr = peripheral.address();
    debug!("📢 Sending ANNOUNCE to {}", addr);
    debug!("ANNOUNCE details: nickname='{}', peer_id={}", nickname, peer_id);
    
    let signing_public_key = signing_keypair.public_key();
    
    // Create announcement packet
    let announce = AnnouncementPacket {
        nickname: nickname.to_string(),
        noise_public_key,
        signing_public_key,
        direct_neighbors: vec![], // Empty for now
    };
    
    // Encode as TLV
    let announce_payload = announce.encode()
        .context("Failed to encode announcement")?;
    debug!("Announcement TLV payload: {} bytes", announce_payload.len());
    
    // Create Bitchat packet
    let mut packet = BitchatPacket::new(
        MessageType::Announce,
        peer_id,
        announce_payload,
        7, // TTL: 7 hops max (per protocol spec)
    );
    
    // Sign the packet (required by iOS)
    signing_keypair.sign_packet(&mut packet)
        .context("Failed to sign ANNOUNCE packet")?;
    debug!("✍️ Signed ANNOUNCE packet with Ed25519 signature");
    
    // Verify our own signature to ensure it's valid
    if let Err(e) = crate::crypto::verify_signature(&packet, &signing_public_key) {
        tracing::error!("❌ Self-verification FAILED for our ANNOUNCE: {}", e);
        return Err(anyhow::anyhow!("ANNOUNCE signature self-verification failed: {}", e));
    }
    tracing::debug!("✅ Self-verified ANNOUNCE signature is valid");
    
    // Encode packet
    let packet_bytes = packet.encode()
        .context("Failed to encode packet")?;
    debug!("📦 Encoded ANNOUNCE packet: {} bytes", packet_bytes.len());
    debug!("Packet bytes: {:02x?}", &packet_bytes[..packet_bytes.len().min(50)]);
    
    // Get characteristic
    let characteristics = peripheral.characteristics();
    let our_char = characteristics
        .iter()
        .find(|c| c.uuid == CHARACTERISTIC_UUID)
        .context("Characteristic not found")?;
    
    // Write to characteristic
    peripheral.write(our_char, &packet_bytes, WriteType::WithResponse).await
        .context("Failed to write announce packet")?;
    
    debug!("✅ ANNOUNCE sent to {}", addr);
    Ok(())
}

/// Start listening for notifications from a connected peripheral
pub async fn start_notification_listener(
    peripheral: Peripheral,
    ble_tx: tokio::sync::mpsc::UnboundedSender<String>,
    packet_processor: Arc<PacketProcessor>,
) {
    let addr = peripheral.address();
    info!("👂 Starting notification listener for {}", addr);
    
    tokio::spawn(async move {
        // Get notification stream
        let mut notification_stream = match peripheral.notifications().await {
            Ok(stream) => stream,
            Err(e) => {
                tracing::error!("Failed to get notification stream from {}: {}", addr, e);
                return;
            }
        };
        
        // Listen for notifications
        use futures::StreamExt;
        while let Some(notification) = notification_stream.next().await {
            debug!("📨 Received {} bytes from {}", notification.value.len(), addr);
            
            // Process via shared packet processor (deduplication happens here)
            if let Err(e) = packet_processor.process_received_packet(
                &notification.value, 
                "notification", 
                &ble_tx
            ).await {
                warn!("Failed to process notification from {}: {}", addr, e);
            }
        }
        
        debug!("👋 Notification listener ended for {}", addr);
    });
}

/// Send a public message to a peripheral
pub async fn send_message(
    peripheral: &Peripheral,
    sender_id: PeerID,
    message: &str,
    signing_keypair: &crate::crypto::SigningKeyPair,
) -> Result<()> {
    let addr = peripheral.address();
    debug!("💬 Sending message to {}: {}", addr, message);
    
    // Create message packet with TTL of 7
    let mut packet = BitchatPacket::new(
        MessageType::Message,
        sender_id,
        message.as_bytes().to_vec(),
        7, // TTL
    );
    
    // Sign the packet (required by iOS)
    signing_keypair.sign_packet(&mut packet)
        .context("Failed to sign MESSAGE packet")?;
    debug!("✍️ Signed MESSAGE packet with Ed25519 signature");
    
    // Encode packet
    let data = packet.encode()?;
    debug!("📦 Encoded message packet: {} bytes", data.len());
    debug!("Packet bytes: {:02x?}", &data[..data.len().min(50)]);
    
    // Get characteristic
    let chars = peripheral.characteristics();
    let char = chars.iter()
        .find(|c| c.uuid == CHARACTERISTIC_UUID)
        .ok_or_else(|| anyhow::anyhow!("Characteristic not found"))?;
    
    // Write message
    peripheral.write(char, &data, WriteType::WithResponse).await
        .context("Failed to write message")?;
    
    debug!("✅ Message sent to {}", addr);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    
    #[tokio::test]
    #[ignore] // Requires actual Bluetooth hardware
    async fn test_scan_for_services() {
        let result = scan_for_services(Duration::from_secs(5)).await;
        assert!(result.is_ok());
    }
}
