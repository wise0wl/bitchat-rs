//! Application state for the TUI

use crate::types::{PeerID, Message};
use std::collections::{HashMap, VecDeque};
use chrono::{DateTime, Utc};
use std::time::{Duration, Instant};

/// Maximum messages to keep in history
const MAX_MESSAGES: usize = 1000;

/// Peer timeout duration (60 seconds without announcement)
const PEER_TIMEOUT: Duration = Duration::from_secs(60);

/// Application state
pub struct App {
    /// Current user's nickname
    pub nickname: String,
    
    /// Current user's peer ID
    pub peer_id: PeerID,
    
    /// Current channel
    pub current_channel: String,
    
    /// Available channels
    pub channels: Vec<String>,
    
    /// Online users with their last seen timestamp
    pub online_users: HashMap<String, Instant>,
    
    /// Peer ID to nickname mapping
    pub peer_nicknames: HashMap<PeerID, String>,
    
    /// Messages for each channel
    pub messages: HashMap<String, VecDeque<ChatMessage>>,
    
    /// Input buffer
    pub input: String,
    
    /// Input cursor position
    pub cursor_position: usize,
    
    /// Command history
    pub command_history: VecDeque<String>,
    
    /// Command history index
    pub history_index: Option<usize>,
    
    /// Sidebar selected index
    pub sidebar_index: usize,
    
    /// Message scroll offset
    pub message_scroll: usize,
    
    /// Show help overlay
    pub show_help: bool,
    
    /// Status message
    pub status: Option<String>,
    
    /// Connection status
    pub connected: bool,
}

/// A chat message
#[derive(Debug, Clone)]
pub struct ChatMessage {
    pub timestamp: DateTime<Utc>,
    pub sender: String,
    pub content: String,
    pub is_system: bool,
    pub is_direct: bool,
}

impl App {
    /// Create a new app
    pub fn new(nickname: String, peer_id: PeerID) -> Self {
        let mut app = App {
            nickname,
            peer_id,
            current_channel: "#public".to_string(),
            channels: vec!["#public".to_string(), "*system*".to_string()],
            online_users: HashMap::new(),
            peer_nicknames: HashMap::new(),
            messages: HashMap::new(),
            input: String::new(),
            cursor_position: 0,
            command_history: VecDeque::new(),
            history_index: None,
            sidebar_index: 0,
            message_scroll: 0,
            show_help: false,
            status: None,
            connected: false,
        };
        
        // Add welcome message to public channel
        app.add_system_message("#public", "Welcome to Bitchat! Type /help for commands.");
        app.add_system_message("*system*", "System messages (joins, timeouts, sync) appear here.");
        app
    }
    
    /// Add a system message
    pub fn add_system_message(&mut self, channel: &str, content: &str) {
        let msg = ChatMessage {
            timestamp: Utc::now(),
            sender: "System".to_string(),
            content: content.to_string(),
            is_system: true,
            is_direct: false,
        };
        
        self.add_message(channel, msg);
    }
    
    /// Add a chat message
    pub fn add_message(&mut self, channel: &str, msg: ChatMessage) {
        let msgs = self.messages.entry(channel.to_string()).or_insert_with(VecDeque::new);
        msgs.push_back(msg);
        
        // Keep only MAX_MESSAGES
        while msgs.len() > MAX_MESSAGES {
            msgs.pop_front();
        }
        
        // Auto-scroll to bottom
        self.message_scroll = msgs.len().saturating_sub(1);
    }
    
    /// Add a user message
    pub fn add_user_message(&mut self, channel: &str, sender: &str, content: &str) {
        let msg = ChatMessage {
            timestamp: Utc::now(),
            sender: sender.to_string(),
            content: content.to_string(),
            is_system: false,
            is_direct: false,
        };
        
        self.add_message(channel, msg);
    }
    
    /// Add a direct message
    pub fn add_direct_message(&mut self, sender: &str, content: &str) {
        let msg = ChatMessage {
            timestamp: Utc::now(),
            sender: sender.to_string(),
            content: content.to_string(),
            is_system: false,
            is_direct: true,
        };
        
        // DMs go to a special channel
        let dm_channel = format!("@{}", sender);
        self.add_message(&dm_channel, msg);
        
        // Add DM channel if not exists
        if !self.channels.contains(&dm_channel) {
            self.channels.push(dm_channel);
        }
    }
    
    /// Get messages for current channel
    pub fn current_messages(&self) -> Vec<&ChatMessage> {
        self.messages
            .get(&self.current_channel)
            .map(|msgs| msgs.iter().collect())
            .unwrap_or_default()
    }
    
    /// Join a channel
    pub fn join_channel(&mut self, channel: &str) {
        if !self.channels.contains(&channel.to_string()) {
            self.channels.push(channel.to_string());
            self.add_system_message(channel, &format!("Joined {}", channel));
        }
        self.current_channel = channel.to_string();
        
        // Update sidebar index
        if let Some(idx) = self.channels.iter().position(|c| c == channel) {
            self.sidebar_index = idx;
        }
    }
    
    /// Leave current channel
    pub fn leave_channel(&mut self) {
        if self.current_channel == "#public" {
            self.add_system_message("#public", "Cannot leave #public channel");
            return;
        }
        
        let leaving = self.current_channel.clone();
        self.channels.retain(|c| c != &leaving);
        self.current_channel = "#public".to_string();
        self.sidebar_index = 0;
        
        self.add_system_message("#public", &format!("Left {}", leaving));
    }
    
    /// Clear current channel messages
    pub fn clear_messages(&mut self) {
        if let Some(msgs) = self.messages.get_mut(&self.current_channel) {
            msgs.clear();
        }
        self.message_scroll = 0;
    }
    
    /// Add to command history
    pub fn add_to_history(&mut self, command: &str) {
        self.command_history.push_back(command.to_string());
        if self.command_history.len() > 100 {
            self.command_history.pop_front();
        }
        self.history_index = None;
    }
    
    /// Navigate command history up
    pub fn history_up(&mut self) {
        if self.command_history.is_empty() {
            return;
        }
        
        let new_index = match self.history_index {
            None => Some(self.command_history.len() - 1),
            Some(idx) if idx > 0 => Some(idx - 1),
            Some(idx) => Some(idx),
        };
        
        if let Some(idx) = new_index {
            self.history_index = Some(idx);
            if let Some(cmd) = self.command_history.get(idx) {
                self.input = cmd.clone();
                self.cursor_position = self.input.len();
            }
        }
    }
    
    /// Navigate command history down
    pub fn history_down(&mut self) {
        if let Some(idx) = self.history_index {
            if idx < self.command_history.len() - 1 {
                self.history_index = Some(idx + 1);
                if let Some(cmd) = self.command_history.get(idx + 1) {
                    self.input = cmd.clone();
                    self.cursor_position = self.input.len();
                }
            } else {
                self.history_index = None;
                self.input.clear();
                self.cursor_position = 0;
            }
        }
    }
    
    /// Insert character at cursor
    pub fn insert_char(&mut self, c: char) {
        self.input.insert(self.cursor_position, c);
        self.cursor_position += 1;
    }
    
    /// Delete character before cursor
    pub fn delete_char(&mut self) {
        if self.cursor_position > 0 {
            self.input.remove(self.cursor_position - 1);
            self.cursor_position -= 1;
        }
    }
    
    /// Move cursor left
    pub fn move_cursor_left(&mut self) {
        if self.cursor_position > 0 {
            self.cursor_position -= 1;
        }
    }
    
    /// Move cursor right
    pub fn move_cursor_right(&mut self) {
        if self.cursor_position < self.input.len() {
            self.cursor_position += 1;
        }
    }
    
    /// Set status message
    pub fn set_status(&mut self, msg: &str) {
        self.status = Some(msg.to_string());
    }
    
    /// Clear status message
    pub fn clear_status(&mut self) {
        self.status = None;
    }
    
    /// Add a peer to online users list (or update their last seen time)
    pub fn add_peer(&mut self, nickname: &str) {
        self.online_users.insert(nickname.to_string(), Instant::now());
    }
    
    /// Add or update peer_id → nickname mapping
    pub fn add_peer_mapping(&mut self, peer_id: PeerID, nickname: &str) {
        self.peer_nicknames.insert(peer_id, nickname.to_string());
        self.add_peer(nickname);
    }
    
    /// Get nickname for a peer_id
    pub fn get_peer_nickname(&self, peer_id: &PeerID) -> Option<&str> {
        self.peer_nicknames.get(peer_id).map(|s| s.as_str())
    }
    
    /// Remove a peer from online users list
    pub fn remove_peer(&mut self, nickname: &str) {
        self.online_users.remove(nickname);
    }
    
    /// Remove stale peers that haven't been seen in PEER_TIMEOUT seconds
    /// Returns true if any peers were removed
    pub fn cleanup_stale_peers(&mut self) -> bool {
        let now = Instant::now();
        let mut to_remove = Vec::new();
        
        for (nickname, last_seen) in &self.online_users {
            if now.duration_since(*last_seen) > PEER_TIMEOUT {
                to_remove.push(nickname.clone());
            }
        }
        
        if to_remove.is_empty() {
            return false;
        }
        
        for nickname in to_remove {
            self.online_users.remove(&nickname);
            self.add_system_message(
                "*system*",
                &format!("👋 {} timed out (no activity for 60s)", nickname)
            );
        }
        
        true
    }
    
    /// Get sorted list of online users for display
    pub fn get_online_users_sorted(&self) -> Vec<String> {
        let mut users: Vec<String> = self.online_users.keys().cloned().collect();
        users.sort();
        users
    }
    
    /// Switch to next channel
    pub fn next_channel(&mut self) {
        if self.channels.is_empty() {
            return;
        }
        self.sidebar_index = (self.sidebar_index + 1) % self.channels.len();
        self.current_channel = self.channels[self.sidebar_index].clone();
    }
    
    /// Switch to previous channel
    pub fn prev_channel(&mut self) {
        if self.channels.is_empty() {
            return;
        }
        if self.sidebar_index == 0 {
            self.sidebar_index = self.channels.len() - 1;
        } else {
            self.sidebar_index -= 1;
        }
        self.current_channel = self.channels[self.sidebar_index].clone();
    }
}
