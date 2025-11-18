//! Command parser for IRC-style commands

use anyhow::{Result, bail};

/// IRC-style command
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Display help
    Help,
    /// Set nickname: /name <nick>
    SetName(String),
    /// Join channel: /join #channel [password]
    Join(String, Option<String>),
    /// Leave current channel: /leave
    Leave,
    /// Send direct message: /dm <user> <message>
    DirectMessage(String, String),
    /// List online users: /online
    Online,
    /// Block user: /block <user>
    Block(String),
    /// Clear screen: /clear
    Clear,
    /// Quit application: /quit or /exit
    Quit,
}

impl Command {
    /// Parse a command from input
    pub fn parse(input: &str) -> Result<Self> {
        let input = input.trim();
        
        if !input.starts_with('/') {
            bail!("Commands must start with /");
        }
        
        let parts: Vec<&str> = input[1..].split_whitespace().collect();
        
        if parts.is_empty() {
            bail!("Empty command");
        }
        
        let cmd = parts[0].to_lowercase();
        
        match cmd.as_str() {
            "help" | "h" | "?" => Ok(Command::Help),
            
            "name" | "nick" => {
                if parts.len() < 2 {
                    bail!("Usage: /name <nickname>");
                }
                Ok(Command::SetName(parts[1].to_string()))
            }
            
            "join" | "j" => {
                if parts.len() < 2 {
                    bail!("Usage: /join #channel [password]");
                }
                let channel = parts[1].to_string();
                if !channel.starts_with('#') {
                    bail!("Channel names must start with #");
                }
                let password = if parts.len() > 2 {
                    Some(parts[2..].join(" "))
                } else {
                    None
                };
                Ok(Command::Join(channel, password))
            }
            
            "leave" | "part" => Ok(Command::Leave),
            
            "dm" | "msg" | "whisper" => {
                if parts.len() < 3 {
                    bail!("Usage: /dm <user> <message>");
                }
                let user = parts[1].to_string();
                let message = parts[2..].join(" ");
                Ok(Command::DirectMessage(user, message))
            }
            
            "online" | "users" | "who" => Ok(Command::Online),
            
            "block" | "ignore" => {
                if parts.len() < 2 {
                    bail!("Usage: /block <user>");
                }
                Ok(Command::Block(parts[1].to_string()))
            }
            
            "clear" | "cls" => Ok(Command::Clear),
            
            "quit" | "exit" | "q" => Ok(Command::Quit),
            
            _ => bail!("Unknown command: /{}", cmd),
        }
    }
    
    /// Get help text for all commands
    pub fn help_text() -> Vec<String> {
        vec![
            "Available Commands:".to_string(),
            "  /help, /h, /?          - Show this help".to_string(),
            "  /name <nick>           - Set your nickname".to_string(),
            "  /join #channel [pass]  - Join a channel".to_string(),
            "  /leave                 - Leave current channel".to_string(),
            "  /dm <user> <message>   - Send direct message".to_string(),
            "  /online                - List online users".to_string(),
            "  /block <user>          - Block a user".to_string(),
            "  /clear                 - Clear message history".to_string(),
            "  /quit, /exit           - Quit Bitchat".to_string(),
            "".to_string(),
            "Keyboard Shortcuts:".to_string(),
            "  Ctrl+C, Ctrl+Q         - Quit".to_string(),
            "  Ctrl+L                 - Clear screen".to_string(),
            "  Tab                    - Next channel".to_string(),
            "  Shift+Tab              - Previous channel".to_string(),
            "  Alt+1 through Alt+9    - Quick switch to channel".to_string(),
            "  Up/Down arrows         - Navigate command history".to_string(),
            "  F1                     - Toggle this help".to_string(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    
    #[test]
    fn test_parse_help() {
        assert_eq!(Command::parse("/help").unwrap(), Command::Help);
        assert_eq!(Command::parse("/h").unwrap(), Command::Help);
        assert_eq!(Command::parse("/?").unwrap(), Command::Help);
    }
    
    #[test]
    fn test_parse_name() {
        assert_eq!(
            Command::parse("/name alice").unwrap(),
            Command::SetName("alice".to_string())
        );
    }
    
    #[test]
    fn test_parse_join() {
        assert_eq!(
            Command::parse("/join #general").unwrap(),
            Command::Join("#general".to_string(), None)
        );
        assert_eq!(
            Command::parse("/join #private secret123").unwrap(),
            Command::Join("#private".to_string(), Some("secret123".to_string()))
        );
    }
    
    #[test]
    fn test_parse_dm() {
        assert_eq!(
            Command::parse("/dm bob Hello there!").unwrap(),
            Command::DirectMessage("bob".to_string(), "Hello there!".to_string())
        );
    }
    
    #[test]
    fn test_parse_quit() {
        assert_eq!(Command::parse("/quit").unwrap(), Command::Quit);
        assert_eq!(Command::parse("/exit").unwrap(), Command::Quit);
    }
    
    #[test]
    fn test_invalid_command() {
        assert!(Command::parse("/invalid").is_err());
        assert!(Command::parse("not a command").is_err());
    }
}
