//! Test packet encoding/decoding

use anyhow::Result;

// Since we're an example, we need to reference the crate by its Cargo.toml name
mod protocol {
    pub use bitchat_rs::protocol::*;
}
mod types {
    pub use bitchat_rs::types::*;
}

use protocol::{BitchatPacket, MessageType, AnnouncementPacket};
use types::PeerID;

fn main() -> anyhow::Result<()> {
    // Create a test peer ID
    let peer_id = PeerID([0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88]);
    
    // Test 1: ANNOUNCE packet
    println!("=== ANNOUNCE Packet ===");
    let announce = AnnouncementPacket {
        nickname: "RustNode".to_string(),
        noise_public_key: [0u8; 32],
        signing_public_key: [0u8; 32],
        direct_neighbors: vec![],
    };
    let announce_payload = announce.encode()?;
    let announce_packet = BitchatPacket::new(
        MessageType::Announce,
        peer_id,
        announce_payload,
        7,
    );
    let announce_bytes = announce_packet.encode()?;
    println!("Length: {} bytes", announce_bytes.len());
    println!("Hex: {:02x?}", &announce_bytes[..announce_bytes.len().min(80)]);
    println!();
    
    // Test 2: Message packet
    println!("=== MESSAGE Packet ===");
    let message = "Hello from Rust!";
    let msg_packet = BitchatPacket::new(
        MessageType::Message,
        peer_id,
        message.as_bytes().to_vec(),
        7,
    );
    let msg_bytes = msg_packet.encode()?;
    println!("Length: {} bytes", msg_bytes.len());
    println!("Hex: {:02x?}", &msg_bytes);
    println!();
    
    // Test 3: Decode and re-encode
    println!("=== Decode Test ===");
    match BitchatPacket::decode(&msg_bytes) {
        Ok(decoded) => {
            println!("✅ Decoded successfully");
            println!("Type: {:02x}", decoded.msg_type);
            println!("TTL: {}", decoded.ttl);
            println!("Payload: {:?}", String::from_utf8(decoded.payload.clone()));
        }
        Err(e) => {
            println!("❌ Decode failed: {}", e);
        }
    }
    
    Ok(())
}
