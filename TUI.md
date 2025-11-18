# Bitchat TUI

Terminal User Interface for Bitchat-rs

## Features

### 3-Panel Layout
- **Sidebar (Left)**: Lists channels and online users
  - Channels panel shows all joined channels (📢 for public channels, 💬 for DMs)
  - Online users panel shows active users (👤 icon, highlighted for self)
- **Messages (Center)**: Displays messages for current channel
  - System messages in yellow italic
  - Direct messages tagged with [DM] in magenta
  - User messages with colored sender names
  - Timestamps for all messages
- **Input Box (Bottom)**: Command/message input with cursor
  - Shows current nickname
  - Type messages or IRC-style commands
- **Status Bar**: Connection status and help hints

### IRC-Style Commands

```
/help, /h, /?          - Show help overlay
/name <nick>           - Set your nickname
/join #channel [pass]  - Join a channel
/leave                 - Leave current channel
/dm <user> <message>   - Send direct message
/online                - List online users
/block <user>          - Block a user
/clear                 - Clear message history
/quit, /exit           - Quit Bitchat
```

### Keyboard Shortcuts

- **Ctrl+C, Ctrl+Q** - Quit application
- **Ctrl+L** - Clear screen
- **F1** - Toggle help overlay
- **Enter** - Send message or execute command
- **Tab** - Cycle through channels
- **Up/Down arrows** - Navigate command history
- **Left/Right arrows** - Move cursor in input
- **Home/End** - Jump to start/end of input
- **Backspace** - Delete character

### Message History
- Up to 1000 messages per channel
- Command history (last 100 commands)
- Auto-scroll to latest message
- Press ESC to close help overlay

## Usage

```bash
# Run with custom nickname
cargo run -- --nickname "Alice"

# Run with default random nickname
cargo run

# Debug mode (logs to stderr)
cargo run -- --debug
```

## Current State

✅ **Implemented**
- Full TUI rendering with ratatui
- IRC-style command parsing
- Message display and history
- Input handling with cursor
- Channel management
- Help overlay

🚧 **TODO** (hooks ready for BLE integration)
- Connect to BLE mesh network
- Broadcast messages via BLE
- Receive messages from peers
- Send encrypted DMs via Noise protocol
- Display real online users
- Auto-update connection status

## Screenshots

The TUI shows:
```
┌Channels──────────┐┌ #public ─────────────────────────────────┐
│📢 #public        ││[18:01:59] *** Welcome to Bitchat!        │
│💬 @alice         ││[18:02:15] <bob> Hey everyone!            │
│                  ││[18:02:20] [DM] <alice> Secret message    │
└──────────────────┘│[18:02:25] <you> Hello!                   │
┌Online (3)────────┐└──────────────────────────────────────────┘
│👤 you            │┌ you ──────────────────────────────────────┐
│👤 alice          ││Type your message here...                 │
│👤 bob            │└──────────────────────────────────────────┘
└──────────────────┘🟢 Connected | Ctrl+C to quit | F1 for help
```

## Architecture

The TUI is built with:
- **ratatui**: Terminal UI framework
- **crossterm**: Terminal control and events
- **chrono**: Message timestamps

Code organization:
- `src/tui/mod.rs` - Module exports and terminal init/restore
- `src/tui/app.rs` - Application state (channels, messages, users)
- `src/tui/ui.rs` - Rendering logic (3-panel layout)
- `src/tui/events.rs` - Event handling (keyboard, resize)
- `src/tui/commands.rs` - Command parsing with tests

## Next Steps

1. Wire up BLE message broadcasting in main event loop
2. Add message receiver callback to display incoming messages
3. Implement Noise-encrypted DM sending
4. Update online users list from BLE announce packets
5. Add visual indicators for unread messages
6. Implement channel password validation
7. Add user blocking functionality
