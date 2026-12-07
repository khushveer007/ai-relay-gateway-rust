use aes_gcm::{
    aead::{Aead, KeyInit, OsRng},
    Aes256Gcm, Nonce,
};
use anyhow::{anyhow, bail, Result};
use argon2::{
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Algorithm, Argon2, Params, Version,
};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use rand::RngCore;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

const KEY_PREFIX_V1: &str = "v1:";
const NONCE_LEN: usize = 12;

/// Derive a 256-bit AES key from an arbitrary secret string via SHA-256.
/// Matches the reference gateway's key derivation so legacy D1 ciphertexts can be decrypted cleanly.
fn derive_aes_key(secret: &str) -> Zeroizing<[u8; 32]> {
    let digest = Sha256::digest(secret.as_bytes());
    let mut key = Zeroizing::new([0u8; 32]);
    key.copy_from_slice(&digest);
    key
}

/// Encrypt plaintext with AES-256-GCM and a fresh 96-bit CSPRNG nonce.
/// Format: `v1:<base64(nonce[12] || ciphertext || tag[16])>`.
pub fn encrypt_secret(plaintext: &str, secret: &str) -> Result<String> {
    if secret.is_empty() {
        bail!("encryption key is empty");
    }
    let key = derive_aes_key(secret);
    let cipher =
        Aes256Gcm::new_from_slice(key.as_ref()).map_err(|e| anyhow!("aes key init failed: {e}"))?;
    let mut nonce_bytes = [0u8; NONCE_LEN];
    OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ct = cipher
        .encrypt(nonce, plaintext.as_bytes())
        .map_err(|e| anyhow!("encryption failed: {e}"))?;
    let mut out = Vec::with_capacity(NONCE_LEN + ct.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ct);
    Ok(format!("{KEY_PREFIX_V1}{}", B64.encode(out)))
}

/// Decrypt AES-256-GCM payload. Accepts both `v1:<base64>` and legacy unprefixed `<base64>` from Cloudflare D1.
pub fn decrypt_secret(payload: &str, secret: &str) -> Result<Zeroizing<String>> {
    if secret.is_empty() {
        bail!("encryption key is empty");
    }
    let encoded = payload.strip_prefix(KEY_PREFIX_V1).unwrap_or(payload);
    let raw = B64
        .decode(encoded.trim())
        .map_err(|e| anyhow!("malformed base64 ciphertext: {e}"))?;
    if raw.len() <= NONCE_LEN {
        bail!("ciphertext too short");
    }
    let (nonce_bytes, ct) = raw.split_at(NONCE_LEN);
    let key = derive_aes_key(secret);
    let cipher =
        Aes256Gcm::new_from_slice(key.as_ref()).map_err(|e| anyhow!("aes key init failed: {e}"))?;
    let pt = cipher
        .decrypt(Nonce::from_slice(nonce_bytes), ct)
        .map_err(|_| anyhow!("decryption failed (wrong ENCRYPTION_KEY or corrupted ciphertext)"))?;
    let s = String::from_utf8(pt).map_err(|e| anyhow!("decrypted secret is not UTF-8: {e}"))?;
    Ok(Zeroizing::new(s))
}

/// SHA-256 lowercase hex digest.
pub fn sha256_hex(input: &str) -> String {
    let digest = Sha256::digest(input.as_bytes());
    hex::encode(digest)
}

/// Constant-time string comparison (hashes both sides to avoid length leaks).
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    let ha = Sha256::digest(a.as_bytes());
    let hb = Sha256::digest(b.as_bytes());
    ha.as_slice().ct_eq(hb.as_slice()).into()
}

/// Hash an admin password with Argon2id (OWASP recommended parameters: 19 MiB, 2 iterations, 1 lane).
pub fn hash_password(password: &str) -> Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    let params =
        Params::new(19 * 1024, 2, 1, None).map_err(|e| anyhow!("invalid argon2 params: {e}"))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let hash = argon2
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| anyhow!("password hashing failed: {e}"))?;
    Ok(hash.to_string())
}

/// Verify a password against an Argon2id PHC hash string.
pub fn verify_password(password: &str, phc_hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(phc_hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

const ALPHANUM: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// Generate a cryptographically secure random alphanumeric token using rejection sampling (no modulo bias).
pub fn random_token(len: usize) -> String {
    let mut out = String::with_capacity(len);
    let mut buf = [0u8; 64];
    let limit = 256 - (256 % ALPHANUM.len()); // 248
    while out.len() < len {
        OsRng.fill_bytes(&mut buf);
        for &b in &buf {
            if (b as usize) < limit {
                out.push(ALPHANUM[(b as usize) % ALPHANUM.len()] as char);
                if out.len() == len {
                    break;
                }
            }
        }
    }
    out
}

/// Generate a secure gateway API key (`sk-gw-<40 chars>`).
pub fn generate_gateway_key() -> String {
    format!("sk-gw-{}", random_token(40))
}

/// Generate a 256-bit hex session or CSRF token.
pub fn random_hex_token(bytes_len: usize) -> String {
    let mut buf = vec![0u8; bytes_len];
    OsRng.fill_bytes(&mut buf);
    hex::encode(buf)
}

/// Produce a safe display hint (`sk-abc…wxyz`) that never reveals the full secret.
pub fn key_hint(key: &str) -> String {
    let trimmed = key.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 10 {
        let prefix: String = chars.iter().take(2).collect();
        format!("{prefix}…")
    } else {
        let prefix: String = chars.iter().take(6).collect();
        let suffix: String = chars[chars.len() - 4..].iter().collect();
        format!("{prefix}…{suffix}")
    }
}

/// Redact any occurrence of a known secret string from diagnostic text before truncating.
pub fn redact_secret(text: &str, secret: &str) -> String {
    if secret.is_empty() {
        return text.to_string();
    }
    text.replace(secret, "***")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aes_gcm_roundtrip_and_unique_nonces() {
        let secret = "super-secret-encryption-key-for-tests-1234";
        let c1 = encrypt_secret("sk-live-secret-value", secret).unwrap();
        let c2 = encrypt_secret("sk-live-secret-value", secret).unwrap();
        assert_ne!(c1, c2);
        assert!(c1.starts_with("v1:"));
        assert_eq!(
            decrypt_secret(&c1, secret).unwrap().as_str(),
            "sk-live-secret-value"
        );
        assert!(decrypt_secret(&c1, "wrong-secret-key-123456").is_err());
    }

    #[test]
    fn legacy_unprefixed_ciphertext_decrypts() {
        let secret = "legacy-secret-key-value-123456";
        let c = encrypt_secret("sk-legacy-abc", secret).unwrap();
        let unprefixed = c.strip_prefix("v1:").unwrap();
        assert_eq!(
            decrypt_secret(unprefixed, secret).unwrap().as_str(),
            "sk-legacy-abc"
        );
    }

    #[test]
    fn argon2id_password_roundtrip() {
        let hash = hash_password("correct-horse-battery-staple").unwrap();
        assert!(hash.starts_with("$argon2id$"));
        assert!(verify_password("correct-horse-battery-staple", &hash));
        assert!(!verify_password("wrong-password", &hash));
    }

    #[test]
    fn key_hint_never_exposes_full_key() {
        assert_eq!(key_hint("sk-1234567890abcdef"), "sk-123…cdef");
        assert_eq!(key_hint("short"), "sh…");
    }
}
