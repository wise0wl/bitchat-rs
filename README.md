# bitchat-rs

Rust implementation of the Bitchat protocol - a decentralized P2P mesh messaging system using Bluetooth Low Energy (BLE).

## Overview

This is a reference implementation compatible with the Swift version at https://github.com/permissionlesstech/bitchat. It provides a terminal-based interface for secure, offline mesh messaging over Bluetooth.

## Features

- ✅ **Binary Protocol Implementation**: Complete packet encoding/decoding with fragmentation support
- ✅ **BLE Transport**: Service discovery, peripheral connection, and characteristic notifications
- ✅ **Message Broadcasting**: Send packets to all connected peripherals
- ✅ **Async Notification Handling**: Non-blocking message receive queue
- ✅ **Cryptographic Primitives**: Ed25519 signatures, X25519 key exchange (ready to integrate)
- 🚧 **BLE Advertising**: Peripheral mode (platform-specific implementation needed)
- 🚧 **Terminal UI**: IRC-style command interface (planned)
- 🚧 **Mesh Routing**: Multi-hop relay with TTL and K-of-N fanout (planned)
- 🚧 **Noise Protocol**: End-to-end encryption for direct messages (planned)

## Quick Start

### Prerequisites

- Rust 1.70+ (install via [rustup](https://rustup.rs/))
- Bluetooth Low Energy adapter
- **macOS**: Works with built-in Bluetooth via CoreBluetooth
- **Linux**: Requires BlueZ 5.44+
- **Windows**: Requires Windows 10/11 with Bluetooth support

### Build

```bash
cargo build --release
```

### Run

```bash
# Scan for services and advertise if none found
cargo run -- --scan-timeout 30 --advertise

# Quick scan (5 seconds)
cargo run -- --scan-timeout 5

# Custom nickname
cargo run -- --nickname "MyNick"

# Enable debug logging
cargo run -- --debug

# If services are found, it will:
# 1. Connect to the first peripheral
# 2. Subscribe to notifications
# 3. Send an announce packet
# 4. Enter message receive loop
```

### Example Output

```bash
$ cargo run -- --nickname "RustNode" --scan-timeout 5

2025-11-17  INFO 🚀 Starting bitchat-rs...
2025-11-17  INFO Using nickname: RustNode
2025-11-17  INFO 📱 Peer ID: 24779f6dfa2340a7
2025-11-17  INFO ✅ BLE service initialized
2025-11-17  INFO 🔍 Scanning for Bitchat services (timeout: 5s)...
2025-11-17  INFO 📡 Using adapter: "CoreBluetooth"
2025-11-17  INFO ✅ Found 1 Bitchat peripheral(s)
2025-11-17  INFO   📱 Found: iPhone (AA:BB:CC:DD:EE:FF)
2025-11-17  INFO 🔗 Connecting to peripheral: AA:BB:CC:DD:EE:FF
2025-11-17  INFO ✅ Connected to AA:BB:CC:DD:EE:FF
2025-11-17  INFO 🔔 Subscribed to notifications
2025-11-17  INFO 📢 Sending announce packet for 'RustNode'
2025-11-17  INFO 💬 Entering message loop (Ctrl+C to exit)...
```

## Project Structure

```
src/
├── main.rs              # CLI entry point with BLE integration
├── types.rs             # Core data structures (PeerID, Message, etc.)
├── protocol/
│   ├── packet.rs        # Binary packet encoding/decoding
│   ├── fragment.rs      # Message fragmentation for BLE MTU
│   └── tlv.rs           # TLV encoding for announce packets
├── ble/
│   ├── mod.rs           # BLE constants and exports
│   ├── discovery.rs     # Service scanning and connection
│   └── service.rs       # BLE service management
├── crypto/              # Cryptography (TODO)
└── tui/                 # Terminal UI (TODO)
```

## Protocol Implementation

### Binary Packet Format

```
Header (14 bytes):
+--------+------+-----+-----------+-------+----------------+
|Version | Type | TTL | Timestamp | Flags | PayloadLength  |
|1 byte  |1 byte|1byte| 8 bytes   | 1 byte| 2 bytes        |
+--------+------+-----+-----------+-------+----------------+

Variable Fields:
- Sender ID (8 bytes)
- Recipient ID (8 bytes, optional)
- Payload (variable)
- Signature (64 bytes Ed25519, optional)
- Route (variable, optional)
```

### Message Types

- `0x01` - Announce: Peer presence notification
- `0x02` - Message: Chat message
- `0x03` - Leave: Peer departure
- `0x04` - RequestSync: Request mesh sync
- `0x10` - NoiseHandshake: Noise protocol handshake
- `0x11` - NoiseEncrypted: Encrypted payload
- `0x20` - Fragment: Message fragment
- `0x22` - FileTransfer: Binary file data

## Development

### Run Tests

```bash
cargo test
```

### Check Code

```bash
cargo clippy -- -D warnings
cargo fmt
```

### Debug Logging

```bash
RUST_LOG=bitchat_rs=trace cargo run
```

## Compatibility

This implementation is designed to be protocol-compatible with:
- [bitchat](https://github.com/permissionlesstech/bitchat) - Swift/iOS reference implementation
- Other Bitchat clients following the protocol specification

## Contributing

Contributions welcome! See [Copilot Instructions](.github/copilot-instructions.md) for architectural guidance.

## License

This project is released into the public domain under the Unlicense. See LICENSE for details.

## References

- [Bitchat Protocol Whitepaper](https://github.com/permissionlesstech/bitchat/blob/main/WHITEPAPER.md)
- [Noise Protocol Framework](https://noiseprotocol.org/)
- [btleplug - Bluetooth LE for Rust](https://github.com/deviceplug/btleplug)
