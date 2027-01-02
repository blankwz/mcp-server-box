use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use base64::Engine;
use rand::RngCore;
use sha2::{Digest, Sha256};
use std::path::Path;

#[cfg(not(test))]
const PBKDF2_ITERATIONS: u32 = 600_000;
#[cfg(test)]
const PBKDF2_ITERATIONS: u32 = 10_000;
const PBKDF2_PREFIX: &str = "$pbkdf2-sha256$";

/// Constant-time byte slice equality to prevent timing side-channel leaks.
/// Uses `std::hint::black_box` to prevent LLVM from introducing short-circuit branches.
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= std::hint::black_box(x ^ y);
    }
    std::hint::black_box(diff) == 0
}

fn hmac_sha256_init(key: &[u8]) -> (Sha256, Sha256) {
    const BLOCK: usize = 64;
    let mut k_block = [0u8; BLOCK];
    if key.len() > BLOCK {
        let h = Sha256::digest(key);
        k_block[..32].copy_from_slice(&h);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; BLOCK];
    let mut opad = [0x5cu8; BLOCK];
    for i in 0..BLOCK {
        ipad[i] ^= k_block[i];
        opad[i] ^= k_block[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    let mut outer = Sha256::new();
    outer.update(opad);
    (inner, outer)
}

#[inline]
fn hmac_sha256_with_ctx(inner_init: &Sha256, outer_init: &Sha256, msg: &[u8]) -> [u8; 32] {
    let mut inner = inner_init.clone();
    inner.update(msg);
    let inner_hash = inner.finalize();

    let mut outer = outer_init.clone();
    outer.update(inner_hash);
    let out = outer.finalize();
    let mut res = [0u8; 32];
    res.copy_from_slice(&out);
    res
}

pub fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let (inner_init, outer_init) = hmac_sha256_init(key);
    hmac_sha256_with_ctx(&inner_init, &outer_init, msg)
}

fn pbkdf2_hmac_sha256(password: &[u8], salt: &[u8], iterations: u32) -> [u8; 32] {
    let (inner_init, outer_init) = hmac_sha256_init(password);
    let mut first_msg = Vec::with_capacity(salt.len() + 4);
    first_msg.extend_from_slice(salt);
    first_msg.extend_from_slice(&1u32.to_be_bytes());
    let mut u = hmac_sha256_with_ctx(&inner_init, &outer_init, &first_msg);
    let mut out = u;
    for _ in 1..iterations {
        u = hmac_sha256_with_ctx(&inner_init, &outer_init, &u);
        for i in 0..32 {
            out[i] ^= u[i];
        }
    }
    out
}

/// Hash a password with PBKDF2-HMAC-SHA256 (600,000 iterations + 16-byte random salt).
pub fn hash_password(password: &str) -> String {
    let mut salt = [0u8; 16];
    rand::rng().fill_bytes(&mut salt);
    let dk = pbkdf2_hmac_sha256(password.as_bytes(), &salt, PBKDF2_ITERATIONS);
    format!(
        "{}i={}${}${}",
        PBKDF2_PREFIX,
        PBKDF2_ITERATIONS,
        STANDARD_NO_PAD.encode(salt),
        STANDARD_NO_PAD.encode(dk)
    )
}

/// Async wrapper for `hash_password` executed on Tokio's blocking thread pool so
/// 600,000-iteration PBKDF2 never stalls async worker threads.
pub async fn hash_password_async(password: String) -> String {
    tokio::task::spawn_blocking(move || hash_password(&password))
        .await
        .unwrap_or_default()
}

/// Async wrapper for `verify_password` executed on Tokio's blocking thread pool.
pub async fn verify_password_async(password: String, stored: String) -> (bool, bool) {
    tokio::task::spawn_blocking(move || verify_password(&password, &stored))
        .await
        .unwrap_or((false, false))
}

/// Verify a password against either PBKDF2-HMAC-SHA256 or legacy bare SHA-256.
/// Returns `(matched, needs_upgrade)`.
pub fn verify_password(password: &str, stored: &str) -> (bool, bool) {
    let stored = stored.trim();
    if let Some(rest) = stored.strip_prefix(PBKDF2_PREFIX) {
        let parts: Vec<&str> = rest.split('$').collect();
        if parts.len() != 3 {
            return (false, false);
        }
        let iters: u32 = match parts[0].strip_prefix("i=").and_then(|s| s.parse().ok()) {
            Some(i) if (10_000..=5_000_000).contains(&i) => i,
            _ => return (false, false),
        };
        let Ok(salt) = STANDARD_NO_PAD.decode(parts[1]) else {
            return (false, false);
        };
        let Ok(expected) = STANDARD_NO_PAD.decode(parts[2]) else {
            return (false, false);
        };
        let actual = pbkdf2_hmac_sha256(password.as_bytes(), &salt, iters);
        let ok = ct_eq(&actual, &expected);
        return (ok, ok && iters < PBKDF2_ITERATIONS);
    }

    // Legacy 64-hex bare SHA-256 fallback (auto-migrated on login)
    let legacy = hex::encode(Sha256::digest(password.as_bytes()));
    let ok = ct_eq(legacy.as_bytes(), stored.as_bytes());
    (ok, ok)
}

// ---------------------------------------------------------------------------
// Authenticated At-Rest Secret Encryption (`enc:v1:<nonce_b64>:<ct_b64>:<mac_b64>`)
// ---------------------------------------------------------------------------

const ENC_PREFIX: &str = "enc:v1:";

fn load_or_create_master_key(config_path: &Path) -> [u8; 32] {
    static MASTER_KEY_CACHE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, [u8; 32]>>,
    > = std::sync::OnceLock::new();
    let cache_mutex =
        MASTER_KEY_CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));

    let dir = config_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let key_path = dir.join(".master.key");

    let mut cache = cache_mutex.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&cached) = cache.get(&key_path) {
        return cached;
    }

    let read_existing = |p: &Path| -> Option<[u8; 32]> {
        let raw = std::fs::read_to_string(p).ok()?;
        let bytes = hex::decode(raw.trim()).ok()?;
        if bytes.len() == 32 {
            let mut key = [0u8; 32];
            key.copy_from_slice(&bytes);
            Some(key)
        } else {
            None
        }
    };
    if let Some(key) = read_existing(&key_path) {
        if cache.len() < 64 {
            cache.insert(key_path, key);
        }
        return key;
    }
    let mut key = [0u8; 32];
    rand::rng().fill_bytes(&mut key);
    let _ = std::fs::create_dir_all(dir);
    let encoded = hex::encode(key);
    let mut open_opts = std::fs::OpenOptions::new();
    open_opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        open_opts.mode(0o600);
    }
    let final_key = match open_opts.open(&key_path) {
        Ok(mut f) => {
            use std::io::Write;
            let _ = f.write_all(encoded.as_bytes());
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o600));
            }
            key
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            if let Some(existing) = read_existing(&key_path) {
                existing
            } else {
                let _ = std::fs::write(&key_path, encoded);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ =
                        std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o600));
                }
                key
            }
        }
        Err(_) => {
            let _ = std::fs::write(&key_path, encoded);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o600));
            }
            key
        }
    };
    if cache.len() < 64 {
        cache.insert(key_path, final_key);
    }
    final_key
}

fn xor_keystream(enc_key: &[u8; 32], nonce: &[u8; 16], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut counter: u32 = 0;
    let mut offset = 0usize;
    while offset < data.len() {
        let mut msg = [0u8; 20];
        msg[..16].copy_from_slice(nonce);
        msg[16..20].copy_from_slice(&counter.to_be_bytes());
        let block = hmac_sha256(enc_key, &msg);
        let take = (data.len() - offset).min(32);
        for i in 0..take {
            out.push(data[offset + i] ^ block[i]);
        }
        offset += take;
        counter = counter.wrapping_add(1);
    }
    out
}

/// Compute lowercase hex HMAC-SHA256 digest.
pub fn hmac_sha256_hex(key: &[u8], msg: &[u8]) -> String {
    hex::encode(hmac_sha256(key, msg))
}

/// Derive a dedicated 32-byte HMAC signing key for short-lived presigned transfer URLs
/// from the host's `.master.key` (isolated from Bearer tokens and encryption keys).
pub fn derive_transfer_signing_key(config_path: &Path) -> [u8; 32] {
    let master = load_or_create_master_key(config_path);
    hmac_sha256(&master, b"mcp-server-box:transfer-sign-v1")
}

pub fn encrypt_secret(config_path: &Path, plaintext: &str) -> String {
    if plaintext.is_empty() || plaintext.starts_with(ENC_PREFIX) {
        return plaintext.to_string();
    }
    let master = load_or_create_master_key(config_path);
    let enc_key = hmac_sha256(&master, b"mcp-server-box:enc");
    let mac_key = hmac_sha256(&master, b"mcp-server-box:mac");
    let mut nonce = [0u8; 16];
    rand::rng().fill_bytes(&mut nonce);
    let ct = xor_keystream(&enc_key, &nonce, plaintext.as_bytes());
    let mut mac_input = Vec::with_capacity(16 + ct.len());
    mac_input.extend_from_slice(&nonce);
    mac_input.extend_from_slice(&ct);
    let mac = hmac_sha256(&mac_key, &mac_input);
    format!(
        "{}{}:{}:{}",
        ENC_PREFIX,
        STANDARD.encode(nonce),
        STANDARD.encode(ct),
        STANDARD.encode(mac)
    )
}

pub fn decrypt_secret(config_path: &Path, stored: &str) -> String {
    let Some(rest) = stored.strip_prefix(ENC_PREFIX) else {
        return stored.to_string();
    };
    let parts: Vec<&str> = rest.split(':').collect();
    if parts.len() != 3 {
        return String::new();
    }
    let (Ok(nonce_vec), Ok(ct), Ok(expected_mac)) = (
        STANDARD.decode(parts[0]),
        STANDARD.decode(parts[1]),
        STANDARD.decode(parts[2]),
    ) else {
        return String::new();
    };
    if nonce_vec.len() != 16 || expected_mac.len() != 32 {
        return String::new();
    }
    let mut nonce = [0u8; 16];
    nonce.copy_from_slice(&nonce_vec);
    let master = load_or_create_master_key(config_path);
    let enc_key = hmac_sha256(&master, b"mcp-server-box:enc");
    let mac_key = hmac_sha256(&master, b"mcp-server-box:mac");
    let mut mac_input = Vec::with_capacity(16 + ct.len());
    mac_input.extend_from_slice(&nonce);
    mac_input.extend_from_slice(&ct);
    let actual_mac = hmac_sha256(&mac_key, &mac_input);
    if !ct_eq(&actual_mac, &expected_mac) {
        return String::new();
    }
    let pt = xor_keystream(&enc_key, &nonce, &ct);
    String::from_utf8(pt).unwrap_or_default()
}

// ---------------------------------------------------------------------------
// RFC 6238 TOTP (HMAC-SHA1, 6 digits, 30s period, ±1 window tolerance)
// ---------------------------------------------------------------------------

const BASE32_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

pub fn generate_totp_secret() -> String {
    let mut raw = [0u8; 20];
    rand::rng().fill_bytes(&mut raw);
    base32_encode(&raw)
}

fn base32_encode(data: &[u8]) -> String {
    let mut out = String::new();
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for &b in data {
        buf = (buf << 8) | (b as u32);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            let idx = ((buf >> bits) & 0x1f) as usize;
            out.push(BASE32_ALPHABET[idx] as char);
        }
    }
    if bits > 0 {
        let idx = ((buf << (5 - bits)) & 0x1f) as usize;
        out.push(BASE32_ALPHABET[idx] as char);
    }
    out
}

fn base32_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for ch in s.chars() {
        if ch == '=' || ch == ' ' || ch == '-' {
            continue;
        }
        if !ch.is_ascii() {
            return None;
        }
        let c = ch.to_ascii_uppercase() as u8;
        let val = match c {
            b'A'..=b'Z' => c - b'A',
            b'2'..=b'7' => c - b'2' + 26,
            _ => return None,
        };
        buf = (buf << 5) | (val as u32);
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

fn sha1_digest(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x67452301;
    let mut h1: u32 = 0xEFCDAB89;
    let mut h2: u32 = 0x98BADCFE;
    let mut h3: u32 = 0x10325476;
    let mut h4: u32 = 0xC3D2E1F0;

    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut out = [0u8; 20];
    out[0..4].copy_from_slice(&h0.to_be_bytes());
    out[4..8].copy_from_slice(&h1.to_be_bytes());
    out[8..12].copy_from_slice(&h2.to_be_bytes());
    out[12..16].copy_from_slice(&h3.to_be_bytes());
    out[16..20].copy_from_slice(&h4.to_be_bytes());
    out
}

fn hmac_sha1(key: &[u8], msg: &[u8]) -> [u8; 20] {
    const BLOCK: usize = 64;
    let mut k_block = [0u8; BLOCK];
    if key.len() > BLOCK {
        let h = sha1_digest(key);
        k_block[..20].copy_from_slice(&h);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }
    let mut inner = Vec::with_capacity(BLOCK + msg.len());
    for b in k_block {
        inner.push(b ^ 0x36);
    }
    inner.extend_from_slice(msg);
    let ih = sha1_digest(&inner);

    let mut outer = Vec::with_capacity(BLOCK + 20);
    for b in k_block {
        outer.push(b ^ 0x5c);
    }
    outer.extend_from_slice(&ih);
    sha1_digest(&outer)
}

pub fn totp_code_at(secret_b32: &str, unix_secs: u64) -> Option<String> {
    let key = base32_decode(secret_b32)?;
    let counter = unix_secs / 30;
    let hash = hmac_sha1(&key, &counter.to_be_bytes());
    let offset = (hash[19] & 0x0f) as usize;
    let bin_code = (((hash[offset] & 0x7f) as u32) << 24)
        | ((hash[offset + 1] as u32) << 16)
        | ((hash[offset + 2] as u32) << 8)
        | (hash[offset + 3] as u32);
    Some(format!("{:06}", bin_code % 1_000_000))
}

/// Verify a 6-digit TOTP code within ±1 time-step (30s) and return the matched time-step counter
/// so callers can enforce single-use replay protection.
pub fn verify_totp_step(secret_b32: &str, code: &str) -> Option<u64> {
    let clean: String = code.chars().filter(|c| c.is_ascii_digit()).collect();
    if clean.len() != 6 {
        return None;
    }
    let now = chrono::Utc::now().timestamp().max(0) as u64;
    for delta in [-30i64, 0, 30] {
        let ts = (now as i64 + delta).max(0) as u64;
        if let Some(expected) = totp_code_at(secret_b32, ts) {
            if ct_eq(clean.as_bytes(), expected.as_bytes()) {
                return Some(ts / 30);
            }
        }
    }
    None
}

#[allow(dead_code)]
pub fn verify_totp(secret_b32: &str, code: &str) -> bool {
    verify_totp_step(secret_b32, code).is_some()
}

pub fn build_totp_uri(username: &str, secret_b32: &str) -> String {
    let encoded_user: String = url::form_urlencoded::byte_serialize(username.as_bytes()).collect();
    format!(
        "otpauth://totp/mcp-server-box:{}?secret={}&issuer=mcp-server-box&digits=6&period=30",
        encoded_user, secret_b32
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pbkdf2_and_legacy_sha256_verify_correctly() {
        let hashed = hash_password("MyStrongPass!2026");
        assert!(hashed.starts_with("$pbkdf2-sha256$"));
        assert_eq!(verify_password("MyStrongPass!2026", &hashed), (true, false));
        assert_eq!(verify_password("wrong", &hashed), (false, false));

        // Legacy bare SHA-256 should verify AND request upgrade
        let legacy = hex::encode(Sha256::digest(b"oldpass"));
        assert_eq!(verify_password("oldpass", &legacy), (true, true));
    }

    #[test]
    fn secret_encryption_roundtrip_and_tamper_detection() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = dir.path().join("config.toml");
        let enc = encrypt_secret(&cfg, "sk-super-secret-value");
        assert!(enc.starts_with("enc:v1:"));
        assert_ne!(enc, "sk-super-secret-value");
        assert_eq!(decrypt_secret(&cfg, &enc), "sk-super-secret-value");

        // Tampered ciphertext must fail MAC verification
        let tampered = format!("{}X", &enc[..enc.len() - 1]);
        assert_eq!(decrypt_secret(&cfg, &tampered), "");
    }

    #[test]
    fn totp_rfc6238_vector_and_verify() {
        // RFC 6238 test vector for SHA1 secret "12345678901234567890" at T=59s -> 287082
        let secret_b32 = base32_encode(b"12345678901234567890");
        assert_eq!(totp_code_at(&secret_b32, 59).as_deref(), Some("287082"));

        let gen = generate_totp_secret();
        let now = chrono::Utc::now().timestamp() as u64;
        let code = totp_code_at(&gen, now).unwrap();
        assert!(verify_totp(&gen, &code));
        assert_eq!(verify_totp_step(&gen, &code), Some(now / 30));
        assert!(!verify_totp(&gen, "000000"));
    }

    #[tokio::test]
    async fn async_pbkdf2_wrappers_work() {
        let h = hash_password_async("AsyncPass#2026".to_string()).await;
        assert!(h.starts_with("$pbkdf2-sha256$"));
        assert_eq!(
            verify_password_async("AsyncPass#2026".to_string(), h.clone()).await,
            (true, false)
        );
        assert_eq!(
            verify_password_async("wrong".to_string(), h).await,
            (false, false)
        );
    }
}
