pub mod noise;
pub mod signing;

pub use signing::{SigningKeyPair, verify_signature};
pub use noise::{NoiseSession, NoiseHandshake};

use thiserror::Error;

#[derive(Error, Debug)]
pub enum CryptoError {
    #[error("Invalid signature")]
    InvalidSignature,
    #[error("Key generation failed: {0}")]
    KeyGenerationFailed(String),
    #[error("Noise handshake failed: {0}")]
    NoiseHandshakeFailed(String),
    #[error("Encryption failed: {0}")]
    EncryptionFailed(String),
    #[error("Decryption failed: {0}")]
    DecryptionFailed(String),
}
