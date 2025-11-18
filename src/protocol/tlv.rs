use thiserror::Error;

#[derive(Error, Debug)]
pub enum TLVError {
    #[error("Invalid TLV format")]
    InvalidFormat,
    #[error("TLV field too large")]
    FieldTooLarge,
    #[error("Missing required field: {0}")]
    MissingField(String),
}

/// TLV tag types for announcement packets
#[repr(u8)]
pub enum TLVTag {
    Nickname = 0x01,
    NoisePublicKey = 0x02,
    SigningPublicKey = 0x03,
    DirectNeighbors = 0x04,
}

/// Announcement packet structure (TLV-encoded)
pub struct AnnouncementPacket {
    pub nickname: String,
    pub noise_public_key: [u8; 32],
    pub signing_public_key: [u8; 32],
    pub direct_neighbors: Vec<[u8; 8]>,
}

impl AnnouncementPacket {
    pub fn encode(&self) -> Result<Vec<u8>, TLVError> {
        let mut encoder = TLVEncoder::new();

        // Nickname (TLV 0x01)
        encoder.write_string(TLVTag::Nickname as u8, &self.nickname)?;
        
        // Noise public key (TLV 0x02)
        encoder.write_bytes(TLVTag::NoisePublicKey as u8, &self.noise_public_key)?;
        
        // Signing public key (TLV 0x03)
        encoder.write_bytes(TLVTag::SigningPublicKey as u8, &self.signing_public_key)?;
        
        // Direct neighbors (TLV 0x04) - optional
        if !self.direct_neighbors.is_empty() {
            let mut neighbors_bytes = Vec::new();
            for neighbor in &self.direct_neighbors {
                neighbors_bytes.extend_from_slice(neighbor);
            }
            encoder.write_bytes(TLVTag::DirectNeighbors as u8, &neighbors_bytes)?;
        }

        Ok(encoder.finish())
    }

    pub fn decode(data: &[u8]) -> Result<Self, TLVError> {
        let mut decoder = TLVDecoder::new(data);
        
        let mut nickname: Option<String> = None;
        let mut noise_key: Option<[u8; 32]> = None;
        let mut signing_key: Option<[u8; 32]> = None;
        let mut neighbors: Vec<[u8; 8]> = Vec::new();

        while let Some((tag, value)) = decoder.read_next()? {
            match tag {
                0x01 => {
                    nickname = Some(String::from_utf8(value.to_vec())
                        .map_err(|_| TLVError::InvalidFormat)?);
                }
                0x02 => {
                    if value.len() == 32 {
                        let mut key = [0u8; 32];
                        key.copy_from_slice(value);
                        noise_key = Some(key);
                    }
                }
                0x03 => {
                    if value.len() == 32 {
                        let mut key = [0u8; 32];
                        key.copy_from_slice(value);
                        signing_key = Some(key);
                    }
                }
                0x04 => {
                    // Parse neighbors (8 bytes each)
                    for chunk in value.chunks_exact(8) {
                        let mut neighbor = [0u8; 8];
                        neighbor.copy_from_slice(chunk);
                        neighbors.push(neighbor);
                    }
                }
                _ => {} // Unknown tag, skip
            }
        }

        Ok(AnnouncementPacket {
            nickname: nickname.ok_or(TLVError::MissingField("nickname".to_string()))?,
            noise_public_key: noise_key.ok_or(TLVError::MissingField("noise_public_key".to_string()))?,
            signing_public_key: signing_key.ok_or(TLVError::MissingField("signing_public_key".to_string()))?,
            direct_neighbors: neighbors,
        })
    }
}

/// Simple TLV encoder
pub struct TLVEncoder {
    buffer: Vec<u8>,
}

impl TLVEncoder {
    pub fn new() -> Self {
        TLVEncoder {
            buffer: Vec::new(),
        }
    }

    pub fn write_bytes(&mut self, tag: u8, value: &[u8]) -> Result<(), TLVError> {
        if value.len() > 255 {
            return Err(TLVError::FieldTooLarge);
        }
        
        self.buffer.push(tag);
        self.buffer.push(value.len() as u8);
        self.buffer.extend_from_slice(value);
        Ok(())
    }

    pub fn write_string(&mut self, tag: u8, value: &str) -> Result<(), TLVError> {
        self.write_bytes(tag, value.as_bytes())
    }

    pub fn finish(self) -> Vec<u8> {
        self.buffer
    }
}

/// Simple TLV decoder
pub struct TLVDecoder<'a> {
    data: &'a [u8],
    offset: usize,
}

impl<'a> TLVDecoder<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        TLVDecoder { data, offset: 0 }
    }

    pub fn read_next(&mut self) -> Result<Option<(u8, &'a [u8])>, TLVError> {
        if self.offset >= self.data.len() {
            return Ok(None);
        }

        if self.offset + 2 > self.data.len() {
            return Err(TLVError::InvalidFormat);
        }

        let tag = self.data[self.offset];
        let length = self.data[self.offset + 1] as usize;
        self.offset += 2;

        if self.offset + length > self.data.len() {
            return Err(TLVError::InvalidFormat);
        }

        let value = &self.data[self.offset..self.offset + length];
        self.offset += length;

        Ok(Some((tag, value)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_announcement_encode_decode() {
        let announce = AnnouncementPacket {
            nickname: "TestUser".to_string(),
            noise_public_key: [1u8; 32],
            signing_public_key: [2u8; 32],
            direct_neighbors: vec![[3, 4, 5, 6, 7, 8, 9, 10]],
        };

        let encoded = announce.encode().unwrap();
        let decoded = AnnouncementPacket::decode(&encoded).unwrap();

        assert_eq!(decoded.nickname, "TestUser");
        assert_eq!(decoded.noise_public_key, [1u8; 32]);
        assert_eq!(decoded.signing_public_key, [2u8; 32]);
        assert_eq!(decoded.direct_neighbors.len(), 1);
    }
}
