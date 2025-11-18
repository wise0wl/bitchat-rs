# BLE Peripheral Bridge Implementation

This directory contains the platform-specific BLE peripheral (advertising/server) mode implementations for Bitchat.

## Architecture

```
bridge/
├── mod.rs          # Platform-agnostic trait and manager
├── macos.rs        # CoreBluetooth Objective-C bridge
├── linux.rs        # BlueZ D-Bus bridge (stub)
└── windows.rs      # WinRT bridge (stub)
```

### PeripheralBridge Trait

All platforms implement the `PeripheralBridge` trait, which provides:

- `start_advertising()` - Begin advertising BLE service
- `stop_advertising()` - Stop advertising
- `add_service()` - Add GATT service and characteristics
- `send_notification()` - Send data to subscribed centrals
- `set_subscription_callback()` - Handle central subscriptions
- `set_write_callback()` - Handle central writes
- `is_advertising()` - Check advertising state

### Platform Implementations

#### macOS/iOS (CoreBluetooth)

**Status**: ✅ Fully implemented with Objective-C FFI

The macOS implementation uses:
- `CBPeripheralManager` for advertising and GATT server
- Custom Objective-C delegate created at runtime via `objc` crate
- `CBMutableService` and `CBMutableCharacteristic` for GATT setup
- Automatic memory management with NSAutoreleasePool

**Requirements:**
- Bluetooth permissions in Info.plist (for macOS apps)
- Bluetooth must be powered on
- System Preferences → Security & Privacy → Bluetooth permissions

**Key Features:**
- Full GATT server support
- Characteristic read/write/notify
- Central subscription tracking
- Delegate callbacks for state changes

**Limitations:**
- Requires Bluetooth permission prompts on first run
- 5-second timeout for Bluetooth power-on
- Delegate class may show warnings in test runs (harmless)

#### Linux (BlueZ)

**Status**: 🚧 Stub implementation

To complete the Linux implementation, add the `bluer` crate:

```toml
[target.'cfg(target_os = "linux")'.dependencies]
bluer = "0.17"
```

The implementation will use:
- D-Bus system bus connection
- BlueZ adapter interface (`org.bluez.Adapter1`)
- GATT Application (`org.bluez.GattApplication1`)
- Advertisement (`org.bluez.LEAdvertisement1`)

**Reference:** https://github.com/bluez/bluez/blob/master/doc/advertising-api.txt

#### Windows (WinRT)

**Status**: 🚧 Stub implementation

To complete the Windows implementation, add the `windows` crate:

```toml
[target.'cfg(target_os = "windows")'.dependencies]
windows = { version = "0.52", features = ["Devices_Bluetooth", "Devices_Bluetooth_Advertisement", "Devices_Bluetooth_GenericAttributeProfile"] }
```

The implementation will use:
- `BluetoothLEAdvertisementPublisher` for advertising
- `GattServiceProvider` for GATT server
- `GattLocalCharacteristic` for characteristics

## Usage

```rust
use crate::ble::bridge::PeripheralManager;

// Create manager (automatically selects platform implementation)
let manager = PeripheralManager::new()?;

// Add GATT service
manager.add_service(
    "F47B5E2D-4A9E-4C5A-9B3F-8E1D2C3A4B5C",  // Service UUID
    "A1B2C3D4-E5F6-4A5B-8C9D-0E1F2A3B4C5D"   // Characteristic UUID
).await?;

// Start advertising
manager.start_advertising(
    "F47B5E2D-4A9E-4C5A-9B3F-8E1D2C3A4B5C",  // Service UUID
    "Bitchat"                                  // Service name
).await?;

// Send notification to subscribed centrals
manager.send_notification(
    "A1B2C3D4-E5F6-4A5B-8C9D-0E1F2A3B4C5D",  // Characteristic UUID
    &data                                      // Data bytes
).await?;

// Set write callback
manager.set_write_callback(Arc::new(|data| {
    println!("Received write: {:?}", data);
})).await?;

// Stop advertising
manager.stop_advertising().await?;
```

## Testing

### macOS

```bash
# Run with advertising
cargo run -- --nickname "TestNode" --scan-timeout 5 --advertise

# Expected output:
# 🔊 Starting BLE advertising
# ✅ Added GATT service
# ✅ BLE advertising started
# ⏸️  Press Ctrl+C to stop
```

**Verify with:**
- LightBlue app (iOS/macOS) - scan for "Bitchat" service
- nRF Connect app - view GATT services and characteristics
- Another Bitchat client in Central mode

### Linux

Once bluer is implemented:

```bash
# Check BlueZ version
bluetoothctl --version  # Should be >=5.50

# Run with advertising
cargo run -- --nickname "LinuxNode" --scan-timeout 5 --advertise
```

### Windows

Once WinRT is implemented:

```powershell
# Run with advertising
cargo run -- --nickname "WindowsNode" --scan-timeout 5 --advertise
```

## Troubleshooting

### macOS: "Bluetooth did not power on within timeout"

**Causes:**
- Bluetooth is disabled in System Preferences
- App lacks Bluetooth permissions
- First run requires permission grant

**Solutions:**
1. Enable Bluetooth: System Preferences → Bluetooth → Turn On
2. Grant permissions when prompted
3. Add to Info.plist for bundled apps:
   ```xml
   <key>NSBluetoothAlwaysUsageDescription</key>
   <string>Bitchat needs Bluetooth for mesh networking</string>
   ```

### macOS: "Class BitchatPeripheralDelegate is implemented in both..."

This warning appears when running multiple tests. It's harmless - the Objective-C runtime detects duplicate class registration between test runs. The delegate still functions correctly.

### Linux: "BlueZ advertising not yet implemented"

The Linux bridge needs the `bluer` crate. See the stub implementation in `linux.rs` for the D-Bus API structure.

### Windows: "WinRT advertising not yet implemented"

The Windows bridge needs the `windows` crate with Bluetooth feature flags. See the stub implementation in `windows.rs` for the WinRT API structure.

## Implementation Notes

### Memory Safety

The macOS bridge uses `unsafe` Objective-C FFI but ensures safety through:
- `Arc<Mutex<>>` for shared state
- Proper reference counting via Arc::into_raw/from_raw
- NSAutoreleasePool for memory management
- `Send + Sync` implementations with mutex guards

### Thread Safety

All implementations are thread-safe:
- macOS: Objective-C dispatch queue + Rust mutexes
- Linux: D-Bus is inherently thread-safe
- Windows: WinRT apartment threading model

### Async Integration

The `PeripheralManager` uses `tokio` async/await:
- Blocking operations run in write locks
- Platform callbacks trigger via channels
- No async runtime inside platform-specific code

## Future Enhancements

- [ ] Complete Linux BlueZ implementation
- [ ] Complete Windows WinRT implementation
- [ ] Add MTU negotiation
- [ ] Implement connection management (multiple centrals)
- [ ] Add security features (bonding, encryption)
- [ ] Characteristic descriptor support
- [ ] Extended advertising for longer payloads
- [ ] Background advertising (iOS/macOS)

## References

- **macOS**: [CoreBluetooth Framework](https://developer.apple.com/documentation/corebluetooth)
- **Linux**: [BlueZ D-Bus API](https://github.com/bluez/bluez/tree/master/doc)
- **Windows**: [Windows.Devices.Bluetooth](https://learn.microsoft.com/en-us/uwp/api/windows.devices.bluetooth)
- **Bitchat Protocol**: [Swift Reference Implementation](https://github.com/permissionlesstech/bitchat)
