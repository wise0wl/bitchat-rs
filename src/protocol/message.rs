use crate::types::PeerID;
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};

/// BitchatMessage structure matching Swift's BitchatMessage.swift format
#[derive(Debug, Clone)]
pub struct BitchatMessage {
    pub id: String,
    pub sender: String,
    pub content: String,
    pub timestamp: DateTime<Utc>,
    pub is_relay: bool,
    pub original_sender: Option<String>,
    pub is_private: bool,
    pub recipient_nickname: Option<String>,
    pub sender_peer_id: Option<PeerID>,
    pub mentions: Option<Vec<String>>,
}

impl BitchatMessage {
    pub fn new_public(sender: String, content: String, sender_peer_id: PeerID) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            sender,
            content,
            timestamp: Utc::now(),
            is_relay: false,
            original_sender: None,
            is_private: false,
            recipient_nickname: None,
            sender_peer_id: Some(sender_peer_id),
            mentions: None,
        }
    }

    /// Encode to binary payload matching Swift's toBinaryPayload()
    /// Format:
    /// - Flags: 1 byte
    /// - Timestamp: 8 bytes (milliseconds)
    /// - ID length: 1 byte + ID data
    /// - Sender length: 1 byte + Sender data
    /// - Content length: 2 bytes + Content data
    /// - Optional fields based on flags
    pub fn to_binary_payload(&self) -> Result<Vec<u8>> {
        let mut data = Vec::new();

        // Calculate flags
        let mut flags: u8 = 0;
        if self.is_relay {
            flags |= 0x01;
        }
        if self.is_private {
            flags |= 0x02;
        }
        if self.original_sender.is_some() {
            flags |= 0x04;
        }
        if self.recipient_nickname.is_some() {
            flags |= 0x08;
        }
        if self.sender_peer_id.is_some() {
            flags |= 0x10;
        }
        if self.mentions.is_some() && !self.mentions.as_ref().unwrap().is_empty() {
            flags |= 0x20;
        }
        data.push(flags);

        // Timestamp (8 bytes, big-endian milliseconds)
        let timestamp_millis = self.timestamp.timestamp_millis() as u64;
        data.extend_from_slice(&timestamp_millis.to_be_bytes());

        // ID (1 byte length + data)
        let id_bytes = self.id.as_bytes();
        data.push(id_bytes.len().min(255) as u8);
        data.extend_from_slice(&id_bytes[..id_bytes.len().min(255)]);

        // Sender (1 byte length + data)
        let sender_bytes = self.sender.as_bytes();
        data.push(sender_bytes.len().min(255) as u8);
        data.extend_from_slice(&sender_bytes[..sender_bytes.len().min(255)]);

        // Content (2 bytes length + data)
        let content_bytes = self.content.as_bytes();
        let content_len = content_bytes.len().min(65535) as u16;
        data.extend_from_slice(&content_len.to_be_bytes());
        data.extend_from_slice(&content_bytes[..content_len as usize]);

        // Optional fields
        if let Some(ref original) = self.original_sender {
            let original_bytes = original.as_bytes();
            data.push(original_bytes.len().min(255) as u8);
            data.extend_from_slice(&original_bytes[..original_bytes.len().min(255)]);
        }

        if let Some(ref recipient) = self.recipient_nickname {
            let recipient_bytes = recipient.as_bytes();
            data.push(recipient_bytes.len().min(255) as u8);
            data.extend_from_slice(&recipient_bytes[..recipient_bytes.len().min(255)]);
        }

        if let Some(ref peer_id) = self.sender_peer_id {
            let peer_id_str = peer_id.to_string();
            let peer_id_bytes = peer_id_str.as_bytes();
            data.push(peer_id_bytes.len().min(255) as u8);
            data.extend_from_slice(&peer_id_bytes[..peer_id_bytes.len().min(255)]);
        }

        if let Some(ref mentions) = self.mentions {
            if !mentions.is_empty() {
                data.push(mentions.len().min(255) as u8);
                for mention in mentions {
                    let mention_bytes = mention.as_bytes();
                    data.push(mention_bytes.len().min(255) as u8);
                    data.extend_from_slice(&mention_bytes[..mention_bytes.len().min(255)]);
                }
            }
        }

        Ok(data)
    }

    /// Decode from binary payload
    pub fn from_binary_payload(data: &[u8]) -> Result<Self> {
        let mut offset = 0;

        // Read flags
        if data.len() < 1 {
            anyhow::bail!("Payload too short for flags");
        }
        let flags = data[offset];
        offset += 1;

        let is_relay = (flags & 0x01) != 0;
        let is_private = (flags & 0x02) != 0;
        let has_original_sender = (flags & 0x04) != 0;
        let has_recipient_nickname = (flags & 0x08) != 0;
        let has_sender_peer_id = (flags & 0x10) != 0;
        let has_mentions = (flags & 0x20) != 0;

        // Read timestamp (8 bytes)
        if data.len() < offset + 8 {
            anyhow::bail!("Payload too short for timestamp");
        }
        let timestamp_millis = u64::from_be_bytes(data[offset..offset + 8].try_into()?);
        offset += 8;
        let timestamp = DateTime::from_timestamp_millis(timestamp_millis as i64)
            .context("Invalid timestamp")?;

        // Read ID
        if data.len() < offset + 1 {
            anyhow::bail!("Payload too short for ID length");
        }
        let id_len = data[offset] as usize;
        offset += 1;
        if data.len() < offset + id_len {
            anyhow::bail!("Payload too short for ID");
        }
        let id = String::from_utf8(data[offset..offset + id_len].to_vec())?;
        offset += id_len;

        // Read sender
        if data.len() < offset + 1 {
            anyhow::bail!("Payload too short for sender length");
        }
        let sender_len = data[offset] as usize;
        offset += 1;
        if data.len() < offset + sender_len {
            anyhow::bail!("Payload too short for sender");
        }
        let sender = String::from_utf8(data[offset..offset + sender_len].to_vec())?;
        offset += sender_len;

        // Read content
        if data.len() < offset + 2 {
            anyhow::bail!("Payload too short for content length");
        }
        let content_len = u16::from_be_bytes(data[offset..offset + 2].try_into()?) as usize;
        offset += 2;
        if data.len() < offset + content_len {
            anyhow::bail!("Payload too short for content");
        }
        let content = String::from_utf8(data[offset..offset + content_len].to_vec())?;
        offset += content_len;

        // Read optional fields
        let original_sender = if has_original_sender {
            if data.len() < offset + 1 {
                anyhow::bail!("Payload too short for original sender length");
            }
            let len = data[offset] as usize;
            offset += 1;
            if data.len() < offset + len {
                anyhow::bail!("Payload too short for original sender");
            }
            let s = String::from_utf8(data[offset..offset + len].to_vec())?;
            offset += len;
            Some(s)
        } else {
            None
        };

        let recipient_nickname = if has_recipient_nickname {
            if data.len() < offset + 1 {
                anyhow::bail!("Payload too short for recipient nickname length");
            }
            let len = data[offset] as usize;
            offset += 1;
            if data.len() < offset + len {
                anyhow::bail!("Payload too short for recipient nickname");
            }
            let s = String::from_utf8(data[offset..offset + len].to_vec())?;
            offset += len;
            Some(s)
        } else {
            None
        };

        let sender_peer_id = if has_sender_peer_id {
            if data.len() < offset + 1 {
                anyhow::bail!("Payload too short for sender peer ID length");
            }
            let len = data[offset] as usize;
            offset += 1;
            if data.len() < offset + len {
                anyhow::bail!("Payload too short for sender peer ID");
            }
            let s = String::from_utf8(data[offset..offset + len].to_vec())?;
            offset += len;
            Some(PeerID::from_string(&s))
        } else {
            None
        };

        let mentions = if has_mentions {
            if data.len() < offset + 1 {
                anyhow::bail!("Payload too short for mentions count");
            }
            let count = data[offset] as usize;
            offset += 1;
            let mut mention_list = Vec::new();
            for _ in 0..count {
                if data.len() < offset + 1 {
                    anyhow::bail!("Payload too short for mention length");
                }
                let len = data[offset] as usize;
                offset += 1;
                if data.len() < offset + len {
                    anyhow::bail!("Payload too short for mention");
                }
                let mention = String::from_utf8(data[offset..offset + len].to_vec())?;
                offset += len;
                mention_list.push(mention);
            }
            Some(mention_list)
        } else {
            None
        };

        Ok(Self {
            id,
            sender,
            content,
            timestamp,
            is_relay,
            original_sender,
            is_private,
            recipient_nickname,
            sender_peer_id,
            mentions,
        })
    }
}
