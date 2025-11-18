//! Platform-agnostic BLE peripheral bridge
//!
//! This module provides a unified interface for BLE peripheral (server) mode
//! across different platforms:
//! - macOS/iOS: CoreBluetooth via Objective-C FFI
//! - Linux: BlueZ via bluer crate
//! - Windows: WinRT (future)

use anyhow::Result;
use std::sync::Arc;
use tokio::sync::RwLock;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::CoreBluetoothBridge as PlatformBridge;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::BlueZBridge as PlatformBridge;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub use windows::WinRTBridge as PlatformBridge;

/// Callback for when a central subscribes to notifications
pub type SubscriptionCallback = Arc<dyn Fn(Vec<u8>) + Send + Sync>;

/// Callback for when a central writes to a characteristic
pub type WriteCallback = Arc<dyn Fn(Vec<u8>) + Send + Sync>;

/// Peripheral bridge trait - platform implementations must implement this
pub trait PeripheralBridge: Send + Sync {
    /// Start advertising with the given service UUID
    fn start_advertising(&mut self, service_uuid: &str, service_name: &str) -> Result<()>;
    
    /// Stop advertising
    fn stop_advertising(&mut self) -> Result<()>;
    
    /// Add a GATT service and characteristic
    fn add_service(&mut self, service_uuid: &str, characteristic_uuid: &str) -> Result<()>;
    
    /// Send a notification to subscribed centrals
    fn send_notification(&mut self, characteristic_uuid: &str, data: &[u8]) -> Result<()>;
    
    /// Set callback for when a central subscribes
    fn set_subscription_callback(&mut self, callback: SubscriptionCallback) -> Result<()>;
    
    /// Set callback for when a central writes data
    fn set_write_callback(&mut self, callback: WriteCallback) -> Result<()>;
    
    /// Check if currently advertising
    fn is_advertising(&self) -> bool;
}

/// Unified peripheral manager using platform-specific bridge
pub struct PeripheralManager {
    bridge: Arc<RwLock<PlatformBridge>>,
}

impl PeripheralManager {
    /// Create a new peripheral manager
    pub fn new() -> Result<Self> {
        Ok(PeripheralManager {
            bridge: Arc::new(RwLock::new(PlatformBridge::new()?)),
        })
    }
    
    /// Start advertising
    pub async fn start_advertising(&self, service_uuid: &str, service_name: &str) -> Result<()> {
        let mut bridge = self.bridge.write().await;
        bridge.start_advertising(service_uuid, service_name)
    }
    
    /// Stop advertising
    pub async fn stop_advertising(&self) -> Result<()> {
        let mut bridge = self.bridge.write().await;
        bridge.stop_advertising()
    }
    
    /// Add a GATT service
    pub async fn add_service(&self, service_uuid: &str, characteristic_uuid: &str) -> Result<()> {
        let mut bridge = self.bridge.write().await;
        bridge.add_service(service_uuid, characteristic_uuid)
    }
    
    /// Send notification
    pub async fn send_notification(&self, characteristic_uuid: &str, data: &[u8]) -> Result<()> {
        let mut bridge = self.bridge.write().await;
        bridge.send_notification(characteristic_uuid, data)
    }
    
    /// Send notification (blocking version for use in callbacks)
    pub fn send_notification_blocking(&self, characteristic_uuid: &str, data: &[u8]) -> Result<()> {
        // Use try_write to avoid deadlocks in callback contexts
        let mut bridge = self.bridge.try_write()
            .map_err(|_| anyhow::anyhow!("Failed to acquire write lock"))?;
        bridge.send_notification(characteristic_uuid, data)
    }
    
    /// Set subscription callback
    pub async fn set_subscription_callback(&self, callback: SubscriptionCallback) -> Result<()> {
        let mut bridge = self.bridge.write().await;
        bridge.set_subscription_callback(callback)
    }
    
    /// Set write callback
    pub async fn set_write_callback(&self, callback: WriteCallback) -> Result<()> {
        let mut bridge = self.bridge.write().await;
        bridge.set_write_callback(callback)
    }
    
    /// Check if advertising
    pub async fn is_advertising(&self) -> bool {
        let bridge = self.bridge.read().await;
        bridge.is_advertising()
    }
}

impl Default for PeripheralManager {
    fn default() -> Self {
        Self::new().expect("Failed to create peripheral manager")
    }
}
