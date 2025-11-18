//! TUI-based main entry point

use anyhow::Result;
use clap::Parser;
use crossterm::event::{KeyCode, KeyModifiers};
use tracing::{debug, info, Level};
use tracing_subscriber;
use tracing_appender;
use std::sync::Arc;
use tokio::sync::RwLock;
use btleplug::{api::Peripheral as _, platform::Peripheral};

mod ble;
mod crypto;
mod protocol;
mod tui;
mod types;

use tui::{App, Event, EventHandler, Command};
use crypto::{SigningKeyPair, NoiseHandshake};
use types::PeerID;
use ble::CHARACTERISTIC_UUID_STR;

#[derive(Parser, Debug)]
#[command(name = "bitchat-rs")]
#[command(about = "Rust implementation of the Bitchat protocol - decentralized P2P mesh messaging over BLE")]
struct Args {
    /// Nickname to use in the mesh (defaults to random)
    #[arg(long, default_value = "BitchatUser")]
    nickname: String,
    
    /// Log file path (optional)
    #[arg(long)]
    log_file: Option<String>,
    
    /// Enable debug logging
    #[arg(short, long)]
    debug: bool,
    
    /// Start in headless mode (no TUI)
    #[arg(long)]
    headless: bool,
}

/// Setup logging with optional file output
fn setup_logging(log_file: Option<&str>, debug: bool) -> Result<tracing_appender::non_blocking::WorkerGuard> {
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;
    
    let log_level = if debug { "bitchat_rs=debug,info" } else { "bitchat_rs=info" };
    
    if let Some(log_path) = log_file {
        // Setup with file logging ONLY (no stderr to avoid corrupting TUI)
        let file_appender = tracing_appender::rolling::never(".", log_path);
        let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);
        
        tracing_subscriber::registry()
            .with(tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| log_level.into()))
            .with(tracing_subscriber::fmt::layer()
                .with_writer(non_blocking)
                .with_ansi(false)
                .with_target(true))
            .init();
        
        // Note: Can't log here since we're in file-only mode
        // The TUI will show the log file path instead
        Ok(guard) // Return guard to keep it alive
    } else {
        // Console only (stderr for TUI)
        tracing_subscriber::fmt()
            .with_max_level(if debug { Level::DEBUG } else { Level::INFO })
            .with_target(false)
            .with_writer(std::io::stderr)
            .init();
        
        // Create a dummy guard for consistency
        let (_, guard) = tracing_appender::non_blocking(std::io::sink());
        Ok(guard)
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    // Debug: Verify we reach main
    {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open("main_debug.log").ok();
        if let Some(ref mut file) = f {
            let _ = writeln!(file, "Entered main()");
            let _ = file.flush();
        }
    }
    
    let args = Args::parse();
    
    // Setup logging (keep guard alive for duration of program)
    let _guard = setup_logging(args.log_file.as_deref(), args.debug)?;
    
    {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("main_debug.log").ok();
        if let Some(ref mut file) = f {
            let _ = writeln!(file, "Logging setup complete");
            let _ = file.flush();
        }
    }

    // Generate nickname if not provided
    let nickname = if args.nickname == "BitchatUser" {
        format!("anon_{}", uuid::Uuid::new_v4().to_string()[..8].to_string())
    } else {
        args.nickname.clone()
    };

    // Generate signing keypair for packet authentication
    let signing_keypair = SigningKeyPair::new()?;
    
    // Generate Noise keypair for encrypted DMs
    let noise_handshake = NoiseHandshake::new();
    
    // Derive peer ID from Noise public key (iOS compatibility requirement)
    // iOS expects: SHA-256(noise_public_key).prefix(16 hex chars = 8 bytes)
    let peer_id = {
        use sha2::{Sha256, Digest};
        let noise_public_key = noise_handshake.static_public_key();
        let mut hasher = Sha256::new();
        hasher.update(&noise_public_key);
        let hash = hasher.finalize();
        let mut id = [0u8; 8];
        id.copy_from_slice(&hash[..8]);
        PeerID(id)
    };
    info!("🆔 My peer_id: {} (derived from Noise public key)", peer_id);
    
    // Create packet processor for deduplication (matching iOS architecture)
    let packet_processor = Arc::new(ble::PacketProcessor::new(peer_id));
    info!("🔧 Packet processor initialized with deduplication");

    if args.headless {
        // TODO: Headless mode (no TUI)
        eprintln!("Headless mode not yet implemented");
        return Ok(());
    }

    // Run TUI
    run_tui(nickname, peer_id, args.log_file, signing_keypair, noise_handshake, packet_processor).await
}

async fn run_tui(
    nickname: String,
    peer_id: PeerID,
    log_file: Option<String>,
    signing_keypair: SigningKeyPair,
    noise_handshake: NoiseHandshake,
    packet_processor: Arc<ble::PacketProcessor>,
) -> Result<()> {
    use std::time::Duration;
    
    // Wrap signing_keypair in Arc for sharing across tasks
    let signing_keypair = Arc::new(signing_keypair);
    
    // Debug: Verify we reach run_tui
    {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("main_debug.log").ok();
        if let Some(ref mut file) = f {
            let _ = writeln!(file, "Entered run_tui()");
            let _ = file.flush();
        }
    }
    
    // Initialize terminal
    let mut terminal = tui::init()?;
    
    {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("main_debug.log").ok();
        if let Some(ref mut file) = f {
            let _ = writeln!(file, "Terminal initialized");
            let _ = file.flush();
        }
    }
    
    // Create app state
    let mut app = App::new(nickname.clone(), peer_id);
    app.connected = false;
    
    // Add welcome messages
    app.add_system_message("#public", &format!("Your peer ID: {}", peer_id));
    if let Some(ref log_path) = log_file {
        app.add_system_message("#public", &format!("📝 Logging to: {}", log_path));
    }
    app.add_system_message("#public", "Scanning for nearby Bitchat nodes...");
    app.add_system_message("#public", "Type /help for available commands");
    
    // Debug: Write to file to confirm we reached this point
    {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("startup_debug.log").ok();
        if let Some(ref mut file) = f {
            let _ = writeln!(file, "About to spawn BLE scanning task...");
            let _ = file.flush();
        }
    }
    
    // Channel for BLE events to update UI
    let (ble_tx, mut ble_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    
    // Extract public keys for announcements
    let noise_public_key = noise_handshake.static_public_key();
    let signing_public_key = signing_keypair.public_key_bytes();
    
    // Track connected peripherals (devices we connected to as Central)
    let connected_peripherals: Arc<RwLock<Vec<Peripheral>>> = Arc::new(RwLock::new(Vec::new()));
    
    // Track our peripheral manager (for sending to devices that connected to us as Central)
    let peripheral_manager: Arc<RwLock<Option<Arc<ble::bridge::PeripheralManager>>>> = Arc::new(RwLock::new(None));
    
    // Start BLE advertising
    let ble_tx_adv = ble_tx.clone();
    let nickname_adv = nickname.clone();
    let peer_id_adv = peer_id;
    let manager_store = peripheral_manager.clone();
    let signing_keypair_adv = signing_keypair.clone();
    let packet_processor_adv = packet_processor.clone();
    tokio::spawn(async move {
        debug!("📡 Starting BLE advertising...");
        match ble::advertising::advertise_bitchat_service(
            ble_tx_adv.clone(),
            nickname_adv,
            peer_id_adv,
            noise_public_key,
            signing_keypair_adv,
            packet_processor_adv,
        ).await {
            Ok(manager) => {
                info!("✅ BLE advertising started with PeripheralManager");
                *manager_store.write().await = Some(manager);
                let _ = ble_tx_adv.send("📡 Advertising Bitchat service".to_string());
            }
            Err(e) => {
                tracing::error!("❌ Failed to start advertising: {}", e);
                let _ = ble_tx_adv.send(format!("⚠️  Advertising failed: {}", e));
            }
        }
    });
    
    // Periodic ANNOUNCE broadcast task (every 5 seconds, like iOS)
    let peripheral_manager_announce = peripheral_manager.clone();
    let peer_id_announce = peer_id;
    let nickname_announce = nickname.clone();
    let noise_key_announce = noise_public_key;
    let signing_keypair_announce = signing_keypair.clone();
    tokio::spawn(async move {
        use tokio::time::{sleep, Duration};
        use crate::protocol::{AnnouncementPacket, BitchatPacket, MessageType};
        use crate::ble::SERVICE_UUID_MAINNET;
        
        // Wait a bit for advertising to start
        sleep(Duration::from_secs(2)).await;
        
        debug!("🔁 Starting periodic ANNOUNCE broadcast (every 5s)");
        
        loop {
            sleep(Duration::from_secs(5)).await;
            
            // Check if we have a manager
            let manager_opt = peripheral_manager_announce.read().await;
            if let Some(manager) = manager_opt.as_ref() {
                // Build ANNOUNCE packet
                let announce = AnnouncementPacket {
                    nickname: nickname_announce.clone(),
                    noise_public_key: noise_key_announce,
                    signing_public_key: signing_keypair_announce.public_key(),
                    direct_neighbors: vec![],
                };
                
                match announce.encode() {
                    Ok(announce_payload) => {
                        let mut packet = BitchatPacket::new(
                            MessageType::Announce,
                            peer_id_announce,
                            announce_payload,
                            7,
                        );
                        
                        if let Err(e) = signing_keypair_announce.sign_packet(&mut packet) {
                            tracing::error!("Failed to sign periodic ANNOUNCE: {}", e);
                            continue;
                        }
                        
                        match packet.encode() {
                            Ok(packet_bytes) => {
                                tracing::debug!("📦 Periodic ANNOUNCE packet (first 40 bytes): {:02x?}", &packet_bytes[..packet_bytes.len().min(40)]);
                                if let Err(e) = manager.send_notification(
                                    ble::CHARACTERISTIC_UUID_STR,
                                    &packet_bytes
                                ).await {
                                    tracing::warn!("📢 Periodic ANNOUNCE notification failed (no subscribers?): {}", e);
                                } else {
                                    tracing::info!("📢 Sent periodic ANNOUNCE notification ({} bytes)", packet_bytes.len());
                                }
                            }
                            Err(e) => {
                                tracing::error!("Failed to encode periodic ANNOUNCE: {}", e);
                            }
                        }
                    }
                    Err(e) => {
                        tracing::error!("Failed to encode periodic announcement: {}", e);
                    }
                }
            } else {
                tracing::debug!("⏸️  Peripheral manager not ready for periodic ANNOUNCE");
            }
        }
    });
    
    // Start BLE scanning and connection task
    let peripherals_clone = connected_peripherals.clone();
    let nickname_clone = nickname.clone();
    let peer_id_clone = peer_id;
    let signing_keypair_scan = signing_keypair.clone();
    let _ble_task = tokio::spawn(async move {
        use std::io::Write;
        
        // Also write directly to a debug file to verify task is running
        let mut debug_file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("ble_debug.log")
            .ok();
        
        if let Some(ref mut f) = debug_file {
            let _ = writeln!(f, "BLE task spawned at {:?}", std::time::SystemTime::now());
            let _ = f.flush();
        }
        
        // Start scanning immediately (don't wait for iOS to connect to us first)
        debug!("🔍 Starting BLE scanning immediately...");
        
        if let Some(ref mut f) = debug_file {
            let _ = writeln!(f, "Starting BLE scan loop...");
            let _ = f.flush();
        }
        
        debug!("🔧 BLE scanning task started");
        
        loop {
            // Scan for services (more frequent scans for faster discovery)
            debug!("🔍 Starting BLE scan cycle...");
            
            if let Some(ref mut f) = debug_file {
                let _ = writeln!(f, "Calling scan_for_services...");
                let _ = f.flush();
            }
            
            match ble::discovery::scan_for_services(Duration::from_secs(3)).await {
                Ok(peripherals) => {
                    if peripherals.is_empty() {
                        debug!("📭 No Bitchat services found in this scan");
                    } else {
                        debug!("📱 Found {} Bitchat service(s)", peripherals.len());
                        
                        // Connect to new peripherals
                        let mut connected = peripherals_clone.write().await;
                        for peripheral in peripherals {
                            // Check if already connected
                            let addr = peripheral.address();
                            let already_connected = connected.iter().any(|p| p.address() == addr);
                            
                            if !already_connected {
                                debug!("🔗 Attempting to connect to {}", addr);
                                match ble::discovery::connect_to_peripheral(&peripheral).await {
                                    Ok(_) => {
                                        info!("✅ Successfully connected to {}", addr);
                                        
                                        // Send ANNOUNCE packet
                                        match ble::discovery::send_announce(
                                            &peripheral,
                                            &nickname_clone,
                                            peer_id_clone,
                                            noise_public_key,
                                            &signing_keypair_scan,
                                        ).await {
                                            Ok(_) => {
                                                debug!("📢 Sent ANNOUNCE to {}", addr);
                                            }
                                            Err(e) => {
                                                tracing::error!("Failed to send announce to {}: {}", addr, e);
                                            }
                                        }
                                        
                                        // Start listening for notifications
                                        ble::discovery::start_notification_listener(
                                            peripheral.clone(),
                                            ble_tx.clone(),
                                            packet_processor.clone(),
                                        ).await;
                                        
                                        connected.push(peripheral);
                                        
                                        // Notify UI
                                        let _ = ble_tx.send(format!("✅ Connected to peer {}", addr));
                                    }
                                    Err(e) => {
                                        tracing::error!("❌ Failed to connect to {}: {}", addr, e);
                                    }
                                }
                            }
                        }
                    }
                }
                Err(e) => {
                    tracing::error!("❌ BLE scan error: {}", e);
                    if let Some(ref mut f) = debug_file {
                        let _ = writeln!(f, "Error: {}", e);
                        let _ = f.flush();
                    }
                }
            }
            
            debug!("⏸️  Waiting 5s before next scan...");
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    });
    
    // Debug: Confirm spawn completed
    {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("startup_debug.log").ok();
        if let Some(ref mut file) = f {
            let _ = writeln!(file, "BLE task spawned successfully!");
            let _ = file.flush();
        }
    }
    
    debug!("✅ BLE scanning task spawned");
    
    // Event handler
    let mut event_handler = EventHandler::default();
    
    // Track if we need to redraw
    let mut needs_redraw = true;
    
    // Main loop
    let result = loop {
        // Check for BLE messages and update online peers (limit to avoid blocking)
        let mut msg_count = 0;
        let max_messages_per_iteration = 10; // Don't process more than 10 at once
        while msg_count < max_messages_per_iteration {
            match ble_rx.try_recv() {
                Ok(msg) => {
                    msg_count += 1;
                    debug!("📨 Received message from BLE channel: {}", msg);
                    
                    // Determine which channel to route this message to
                    let target_channel = if msg.contains(" joined (via write)") 
                        || msg.contains("timed out")
                        || msg.contains("RequestSync")
                        || msg.contains("announced as:")
                        || msg.contains("Peer subscribed") {
                        "*system*" // Verbose system messages
                    } else if msg.contains(" joined") {
                        // Don't show "joined" messages in any channel - only track for online list
                        "" // Empty string will be filtered below
                    } else {
                        "#public" // Important messages (actual chat, errors)
                    };
                    
                    // Skip if no target channel (filtered messages)
                    if target_channel.is_empty() {
                        // Still process peer mapping for "joined" messages
                        if msg.contains(" joined") {
                            if let Some(peer_id_start) = msg.find("[peer_id:") {
                                let after_peer_id = &msg[peer_id_start + 9..];
                                if let Some(peer_id_end) = after_peer_id.find("]:") {
                                    let peer_id_hex = &after_peer_id[..peer_id_end];
                                    let message_text = &after_peer_id[peer_id_end + 2..].trim();
                                    
                                    if let Ok(peer_id_bytes) = hex::decode(peer_id_hex) {
                                        if peer_id_bytes.len() == 8 {
                                            let mut arr = [0u8; 8];
                                            arr.copy_from_slice(&peer_id_bytes);
                                            
                                            // Extract nickname from "👤 nickname joined"
                                            if let Some(nick_start) = message_text.find("👤 ") {
                                                let after_emoji = &message_text[nick_start + 4..];
                                                if let Some(nick_end) = after_emoji.find(" joined") {
                                                    let nickname = &after_emoji[..nick_end];
                                                    app.add_peer_mapping(PeerID(arr), nickname);
                                                    debug!("✅ Mapped peer_id {} to nickname {}", peer_id_hex, nickname);
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        continue; // Skip displaying this message
                    }
                    
                    // Check if this is a peer joining (OLD FORMAT - kept for backwards compat)
                    if msg.contains(" joined (via write)") {
                        // Extract nickname and peer_id from "👤 nickname joined (via write) [peer_id:hex]"
                        if let Some(nick_start) = msg.find("👤 ") {
                            let after_emoji = &msg[nick_start + 4..];
                            if let Some(nick_end) = after_emoji.find(" joined") {
                                let nickname = &after_emoji[..nick_end];
                                
                                // Extract peer_id
                                if let Some(peer_id_start) = after_emoji.find("[peer_id:") {
                                    let after_peer_id = &after_emoji[peer_id_start + 9..];
                                    if let Some(peer_id_end) = after_peer_id.find("]") {
                                        let peer_id_hex = &after_peer_id[..peer_id_end];
                                        if let Ok(peer_id_bytes) = hex::decode(peer_id_hex) {
                                            if peer_id_bytes.len() == 8 {
                                                let mut arr = [0u8; 8];
                                                arr.copy_from_slice(&peer_id_bytes);
                                                app.add_peer_mapping(PeerID(arr), nickname);
                                                debug!("✅ Mapped peer_id {} to nickname {}", peer_id_hex, nickname);
                                            }
                                        }
                                    }
                                } else {
                                    // Fallback: just add peer without mapping
                                    app.add_peer(nickname);
                                }
                            }
                        }
                    }
                    // Also check for "announced as:" from discovery
                    else if msg.contains("announced as:") {
                        // Extract nickname from message like "👤 Peer ... announced as: nickname (peer_id: ...)"
                        if let Some(nick_start) = msg.find("announced as: ") {
                            let after_prefix = &msg[nick_start + 14..];
                            if let Some(nick_end) = after_prefix.find(" (peer_id:") {
                                let nickname = &after_prefix[..nick_end];
                                app.add_peer(nickname);
                                debug!("✅ Added peer to online list: {}", nickname);
                            }
                        }
                    }
                    
                    // Check for messages with peer_id that need nickname lookup
                    let display_msg = if msg.contains("[peer_id:") {
                        // Extract peer_id and look up nickname
                        if let Some(peer_id_start) = msg.find("[peer_id:") {
                            let after_peer_id = &msg[peer_id_start + 9..];
                            if let Some(peer_id_end) = after_peer_id.find("]:") {
                                let peer_id_hex = &after_peer_id[..peer_id_end];
                                let message_text = &after_peer_id[peer_id_end + 2..].trim();
                                
                                if let Ok(peer_id_bytes) = hex::decode(peer_id_hex) {
                                    if peer_id_bytes.len() == 8 {
                                        let mut arr = [0u8; 8];
                                        arr.copy_from_slice(&peer_id_bytes);
                                        let peer_id = PeerID(arr);
                                        
                                        // Look up nickname or use peer_id
                                        if let Some(nick) = app.get_peer_nickname(&peer_id) {
                                            // Message format is "nickname: text" - just use the nickname from mapping
                                            if let Some(colon_pos) = message_text.find(": ") {
                                                let actual_message = &message_text[colon_pos + 2..];
                                                format!("{}: {}", nick, actual_message)
                                            } else {
                                                // Fallback: use message as-is
                                                message_text.to_string()
                                            }
                                        } else {
                                            // No nickname mapping yet - use message as-is
                                            message_text.to_string()
                                        }
                                    } else {
                                        msg.clone()
                                    }
                                } else {
                                    msg.clone()
                                }
                            } else {
                                msg.clone()
                            }
                        } else {
                            msg.clone()
                        }
                    } else {
                        msg.clone()
                    };
                    
                    app.add_system_message(target_channel, &display_msg);
                    if msg.contains("Connected") {
                        app.connected = true;
                    }
                    needs_redraw = true;
                }
                Err(_) => break, // No more messages
            }
        }
        if msg_count > 0 {
            debug!("✅ Processed {} messages from BLE channel", msg_count);
        }
        
        // Only render if something changed
        if needs_redraw {
            terminal.draw(|f| tui::ui::render(f, &app))?;
            needs_redraw = false;
        }
        
        // Handle events (async now - allows BLE tasks to run)
        match event_handler.next().await? {
            Event::Quit => break Ok(()),
            
            Event::Key(key) => {
                if app.show_help {
                    // Close help on any key
                    if key.code == KeyCode::Esc || key.code == KeyCode::Char('q') {
                        app.show_help = false;
                        needs_redraw = true;
                    }
                    continue;
                }
                
                match key.code {
                    KeyCode::F(1) => {
                        app.show_help = true;
                        needs_redraw = true;
                    }
                    
                    KeyCode::Char('l') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        app.clear_messages();
                        needs_redraw = true;
                    }
                    
                    KeyCode::Enter => {
                        if !app.input.is_empty() {
                            let input = app.input.clone();
                            app.add_to_history(&input);
                            
                            // Handle command or message
                            if input.starts_with('/') {
                                match Command::parse(&input) {
                                    Ok(cmd) => {
                                        if handle_command(&mut app, cmd).await? {
                                            break Ok(());
                                        }
                                    }
                                    Err(e) => {
                                        app.add_system_message(&app.current_channel.clone(), &format!("Error: {}", e));
                                    }
                                }
                            } else {
                                // Send message to current channel
                                let channel = app.current_channel.clone();
                                app.add_user_message(&channel, &nickname, &input);
                                
                                // Broadcast the message via BLE to all connected peers
                                let peripherals = connected_peripherals.read().await;
                                let manager_opt = peripheral_manager.read().await;
                                
                                let has_central_connections = !peripherals.is_empty();
                                let has_peripheral_connections = manager_opt.is_some();
                                
                                info!("📤 Attempting to send message: central_connections={}, peripheral_manager={}", 
                                    has_central_connections, has_peripheral_connections);
                                
                                if !has_central_connections && !has_peripheral_connections {
                                    app.add_system_message(&channel, "⚠️  No peers connected");
                                } else {
                                    let msg = input.clone();
                                    let peer_id_for_msg = peer_id;
                                    
                                    // Send via Central role (write to peripherals we connected to)
                                    for peripheral in peripherals.iter() {
                                        let peripheral_clone = peripheral.clone();
                                        let msg_clone = msg.clone();
                                        let signing_keypair_clone = signing_keypair.clone();
                                        tokio::spawn(async move {
                                            if let Err(e) = ble::discovery::send_message(
                                                &peripheral_clone,
                                                peer_id_for_msg,
                                                &msg_clone,
                                                &signing_keypair_clone,
                                            ).await {
                                                tracing::error!("Failed to send message via Central: {}", e);
                                            }
                                        });
                                    }
                                    
                                    // Send via Peripheral role (notify centrals that connected to us)
                                    if let Some(ref manager) = *manager_opt {
                                        let manager_clone = manager.clone();
                                        let msg_clone = msg.clone();
                                        tokio::spawn(async move {
                                            // Create message packet
                                            let packet = protocol::BitchatPacket::new(
                                                protocol::MessageType::Message,
                                                peer_id_for_msg,
                                                msg_clone.into_bytes(),
                                                7,
                                            );
                                            
                                            match packet.encode() {
                                                Ok(packet_bytes) => {
                                                    if let Err(e) = manager_clone.send_notification(
                                                        CHARACTERISTIC_UUID_STR,
                                                        &packet_bytes
                                                    ).await {
                                                        tracing::error!("Failed to send notification: {}", e);
                                                    } else {
                                                        tracing::debug!("📢 Sent message notification: {} bytes", packet_bytes.len());
                                                    }
                                                }
                                                Err(e) => {
                                                    tracing::error!("Failed to encode message: {}", e);
                                                }
                                            }
                                        });
                                    }
                                }
                            }
                            
                            app.input.clear();
                            app.cursor_position = 0;
                            needs_redraw = true;
                        }
                    }
                    
                    // Alt/Option + Number keys for quick channel switching (must come BEFORE generic Char)
                    KeyCode::Char(c @ '1'..='9') if key.modifiers.contains(KeyModifiers::ALT) => {
                        let idx = c.to_digit(10).unwrap() as usize - 1;
                        if idx < app.channels.len() {
                            app.sidebar_index = idx;
                            app.current_channel = app.channels[idx].clone();
                            needs_redraw = true;
                        }
                    }
                    
                    KeyCode::Char(c) => {
                        app.insert_char(c);
                        needs_redraw = true;
                    }
                    
                    KeyCode::Backspace => {
                        app.delete_char();
                        needs_redraw = true;
                    }
                    
                    KeyCode::Left => {
                        app.move_cursor_left();
                        needs_redraw = true;
                    }
                    
                    KeyCode::Right => {
                        app.move_cursor_right();
                        needs_redraw = true;
                    }
                    
                    KeyCode::Up => {
                        app.history_up();
                        needs_redraw = true;
                    }
                    
                    KeyCode::Down => {
                        app.history_down();
                        needs_redraw = true;
                    }
                    
                    KeyCode::Tab => {
                        // Cycle forward through channels
                        app.next_channel();
                        needs_redraw = true;
                    }
                    
                    KeyCode::BackTab => {
                        // Cycle backward through channels (Shift+Tab)
                        app.prev_channel();
                        needs_redraw = true;
                    }
                    
                    KeyCode::Home => {
                        app.cursor_position = 0;
                        needs_redraw = true;
                    }
                    
                    KeyCode::End => {
                        app.cursor_position = app.input.len();
                        needs_redraw = true;
                    }
                    
                    KeyCode::Esc => {
                        // Quit application (only reached if help is not shown)
                        break Ok(());
                    }
                    
                    _ => {}
                }
            }
            
            Event::Resize(_, _) => {
                // Terminal will automatically re-render
                needs_redraw = true;
            }
            
            Event::Tick => {
                // Cleanup stale peers on each tick (100ms interval, but cleanup is cheap)
                if app.cleanup_stale_peers() {
                    needs_redraw = true;
                }
            }
        }
    };
    
    // Restore terminal
    tui::restore()?;
    
    result
}

async fn handle_command(app: &mut App, cmd: Command) -> Result<bool> {
    match cmd {
        Command::Help => {
            app.show_help = true;
        }
        
        Command::SetName(new_name) => {
            let old_name = app.nickname.clone();
            app.nickname = new_name.clone();
            app.add_system_message(
                &app.current_channel.clone(),
                &format!("Changed nickname from {} to {}", old_name, new_name),
            );
            // TODO: Send announce packet with new name
        }
        
        Command::Join(channel, _password) => {
            app.join_channel(&channel);
            app.add_system_message(&channel, &format!("Joined {}", channel));
            // TODO: Subscribe to channel broadcasts
        }
        
        Command::Leave => {
            let channel = app.current_channel.clone();
            app.leave_channel();
            app.add_system_message("#public", &format!("Left {}", channel));
            // TODO: Send leave packet
        }
        
        Command::DirectMessage(user, message) => {
            app.add_direct_message(&user, &message);
            app.add_system_message(
                &app.current_channel.clone(),
                &format!("Sent DM to {}: {}", user, message),
            );
            // TODO: Send encrypted DM via Noise protocol
        }
        
        Command::Online => {
            let online_sorted = app.get_online_users_sorted();
            let count = online_sorted.len();
            let users = online_sorted.join(", ");
            app.add_system_message(
                &app.current_channel.clone(),
                &format!("{} users online: {}", count, users),
            );
        }
        
        Command::Block(user) => {
            app.add_system_message(
                &app.current_channel.clone(),
                &format!("Blocked user: {}", user),
            );
            // TODO: Add to blocklist
        }
        
        Command::Clear => {
            app.clear_messages();
        }
        
        Command::Quit => {
            app.add_system_message("#public", "Goodbye!");
            // TODO: Send leave packet
            return Ok(true);
        }
    }
    
    Ok(false)
}
