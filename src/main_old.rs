use anyhow::Result;
use clap::Parser;
use tracing::{info, warn, error, Level};
use tracing_subscriber;
use std::time::Duration;

mod ble;
mod crypto;
mod protocol;
mod tui;
mod types;

use ble::{BLEService, scan_for_services, connect_to_peripheral};
use crypto::{SigningKeyPair, NoiseHandshake};
use types::PeerID;

#[derive(Parser, Debug)]
#[command(name = "bitchat-rs")]
#[command(about = "Rust implementation of the Bitchat protocol - decentralized P2P mesh messaging over BLE")]
struct Args {
    /// Timeout in seconds to scan for existing Bitchat services
    #[arg(long, default_value = "30")]
    scan_timeout: u64,

    /// Advertise a Bitchat service if none found
    #[arg(long, default_value = "true")]
    advertise: bool,

    /// Nickname to use in the mesh (defaults to random)
    #[arg(long)]
    nickname: Option<String>,

    /// Enable debug logging
    #[arg(short, long)]
    debug: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();

    // Initialize logging
    let log_level = if args.debug { Level::DEBUG } else { Level::INFO };
    tracing_subscriber::fmt()
        .with_max_level(log_level)
        .with_target(false)
        .init();

    info!("🚀 Starting bitchat-rs...");
    info!("Scan timeout: {}s, Advertise: {}", args.scan_timeout, args.advertise);

    // Generate nickname if not provided
    let nickname = args.nickname.unwrap_or_else(|| {
        format!("anon_{}", uuid::Uuid::new_v4().to_string()[..8].to_string())
    });
    info!("Using nickname: {}", nickname);

    // Generate peer ID from random UUID
    let peer_id = {
        let uuid = uuid::Uuid::new_v4();
        let bytes = uuid.as_bytes();
        let mut id = [0u8; 8];
        id.copy_from_slice(&bytes[..8]);
        PeerID(id)
    };
    info!("📱 Peer ID: {}", peer_id);

    // Generate signing keypair for packet authentication
    let signing_keypair = SigningKeyPair::generate()?;
    let signing_public_key = signing_keypair.public_key_bytes();
    info!("🔐 Signing public key: {}", hex::encode(signing_public_key));
    
    // Generate Noise keypair for encrypted DMs
    let noise_handshake = NoiseHandshake::new();
    let noise_public_key = noise_handshake.static_public_key();
    info!("🔐 Noise public key: {}", hex::encode(noise_public_key));

    // Initialize BLE service
    let mut ble_service = BLEService::new(peer_id, nickname.clone());
    info!("✅ BLE service initialized");

    // Scan for existing Bitchat services
    let scan_duration = Duration::from_secs(args.scan_timeout);
    let peripherals = scan_for_services(scan_duration).await?;

    if peripherals.is_empty() {
        warn!("⚠️  No Bitchat services found");
        
        if args.advertise {
            info!("📡 Starting advertising mode...");
            
            // Create and start advertiser
            match ble::BLEAdvertiser::new(cfg!(debug_assertions)) {
                Ok(advertiser) => {
                    match advertiser.start_advertising().await {
                        Ok(_) => {
                            info!("✅ BLE advertising started");
                            info!("💡 Other devices can now discover this service");
                            
                            // Keep advertising running
                            info!("⏸️  Press Ctrl+C to stop");
                            tokio::signal::ctrl_c().await?;
                            
                            advertiser.stop_advertising().await?;
                            info!("👋 Stopped advertising");
                        }
                        Err(e) => {
                            error!("❌ Failed to start advertising: {}", e);
                            warn!("⚠️  Running in scan-only mode");
                        }
                    }
                }
                Err(e) => {
                    error!("❌ Failed to create advertiser: {}", e);
                    warn!("⚠️  Running in scan-only mode");
                }
            }
        } else {
            warn!("⚠️  Running in scan-only mode (no advertising)");
        }
    } else {
        info!("✅ Found {} Bitchat service(s)", peripherals.len());
        
        // Connect to the first peripheral
        let peripheral = &peripherals[0];
        match connect_to_peripheral(peripheral).await {
            Ok(_) => {
                ble_service.add_peripheral(peripheral.clone()).await;
                
                // Start listening for notifications
                ble_service.start_notification_handler(peripheral.clone()).await;
                
                // Send initial announce with crypto keys
                ble_service.send_announce(noise_public_key, signing_public_key).await?;
                
                info!("✅ Connected and announced to mesh");
                
                // Simple message loop for testing
                info!("💬 Entering message loop (Ctrl+C to exit)...");
                info!("    You can now receive messages from the mesh");
                
                // Receive and log messages
                while let Some((sender_id, packet)) = ble_service.receive_packet().await {
                    match packet.msg_type {
                        0x01 => { // Announce
                            let payload = String::from_utf8_lossy(&packet.payload);
                            info!("📢 Announce from {}: {}", sender_id, payload);
                        }
                        0x02 => { // Message
                            let content = String::from_utf8_lossy(&packet.payload);
                            info!("💬 Message from {}: {}", sender_id, content);
                        }
                        0x03 => { // Leave
                            info!("👋 {} left the mesh", sender_id);
                        }
                        _ => {
                            info!("📦 Packet type 0x{:02x} from {}", packet.msg_type, sender_id);
                        }
                    }
                }
            }
            Err(e) => {
                warn!("⚠️  Failed to connect to peripheral: {}", e);
            }
        }
    }

    info!("👋 Shutting down bitchat-rs");
    
    Ok(())
}

