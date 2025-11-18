pub mod service;
pub mod discovery;
pub mod advertising;
pub mod bridge;
pub mod packet_processor;

pub use service::BLEService;
pub use discovery::{scan_for_services, advertise_service, connect_to_peripheral};
pub use advertising::BLEAdvertiser;
pub use bridge::{PeripheralManager, PeripheralBridge};
pub use packet_processor::PacketProcessor;

use uuid::Uuid;

// Bitchat service UUIDs
// NOTE: Temporarily forcing mainnet for iOS compatibility
// iOS is using mainnet UUID even in debug builds
pub const SERVICE_UUID: Uuid = Uuid::from_bytes([
    0xF4, 0x7B, 0x5E, 0x2D, 0x4A, 0x9E, 0x4C, 0x5A,
    0x9B, 0x3F, 0x8E, 0x1D, 0x2C, 0x3A, 0x4B, 0x5C, // mainnet (ALWAYS)
]);

/*
// Original debug/release conditional (disabled)
#[cfg(debug_assertions)]
pub const SERVICE_UUID: Uuid = Uuid::from_bytes([
    0xF4, 0x7B, 0x5E, 0x2D, 0x4A, 0x9E, 0x4C, 0x5A,
    0x9B, 0x3F, 0x8E, 0x1D, 0x2C, 0x3A, 0x4B, 0x5A, // testnet
]);

#[cfg(not(debug_assertions))]
pub const SERVICE_UUID: Uuid = Uuid::from_bytes([
    0xF4, 0x7B, 0x5E, 0x2D, 0x4A, 0x9E, 0x4C, 0x5A,
    0x9B, 0x3F, 0x8E, 0x1D, 0x2C, 0x3A, 0x4B, 0x5C, // mainnet
]);
*/

// String versions for FFI/platform APIs
pub const SERVICE_UUID_TESTNET: &str = "F47B5E2D-4A9E-4C5A-9B3F-8E1D2C3A4B5A";
pub const SERVICE_UUID_MAINNET: &str = "F47B5E2D-4A9E-4C5A-9B3F-8E1D2C3A4B5C";

// Active service UUID string (ALWAYS mainnet for iOS compatibility)
pub const SERVICE_UUID_STR: &str = SERVICE_UUID_MAINNET;

/*
// Original debug/release conditional (disabled)
#[cfg(debug_assertions)]
pub const SERVICE_UUID_STR: &str = SERVICE_UUID_TESTNET;

#[cfg(not(debug_assertions))]
pub const SERVICE_UUID_STR: &str = SERVICE_UUID_MAINNET;
*/

pub const CHARACTERISTIC_UUID: Uuid = Uuid::from_bytes([
    0xA1, 0xB2, 0xC3, 0xD4, 0xE5, 0xF6, 0x4A, 0x5B,
    0x8C, 0x9D, 0x0E, 0x1F, 0x2A, 0x3B, 0x4C, 0x5D,
]);

pub const CHARACTERISTIC_UUID_STR: &str = "A1B2C3D4-E5F6-4A5B-8C9D-0E1F2A3B4C5D";

pub const DEFAULT_MTU: usize = 512;
pub const HEADER_OVERHEAD: usize = 42; // L2CAP + ATT + packet header
