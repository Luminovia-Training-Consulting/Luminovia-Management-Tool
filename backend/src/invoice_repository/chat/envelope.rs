//! Versioned envelope compatible with the existing text, S2K and SEIPD
//! packets. Verify the outer context MAC before decoding any OpenPGP packets.
use super::{INVALID, Key, Result};
use hmac::{Hmac, Mac};
use pgp::{
    composed::Message,
    crypto::{hash::HashAlgorithm, sym::SymmetricKeyAlgorithm},
    packet::{
        DataMode, LiteralDataHeader, PacketHeader, PacketTrait, SymEncryptedProtectedData,
        SymKeyEncryptedSessionKey,
    },
    ser::Serialize,
    types::{StringToKey, Tag},
};
use sha2::Sha256;
use std::fmt::Write;
use zeroize::Zeroizing;

fn hex(data: &[u8]) -> String {
    let mut value = String::with_capacity(data.len() * 2);
    for byte in data {
        let _ = write!(value, "{byte:02x}");
    }
    value
}
fn decode(s: &str) -> Result<Vec<u8>> {
    fn digit(d: u8) -> Result<u8> {
        match d {
            b'0'..=b'9' => Ok(d - b'0'),
            b'a'..=b'f' => Ok(d - b'a' + 10),
            _ => Err(INVALID),
        }
    }
    if s.is_empty() || !s.len().is_multiple_of(2) {
        return Err(INVALID);
    }
    s.as_bytes()
        .as_chunks::<2>().0.iter()
        .map(|p| Ok(digit(p[0])? * 16 + digit(p[1])?))
        .collect()
}
fn mac(secret: &str, input: &str) -> Result<Hmac<Sha256>> {
    if secret.len() != 64 {
        return Err(INVALID);
    }
    let key = Zeroizing::new(decode(secret)?);
    let mut h = Hmac::<Sha256>::new_from_slice(&key).map_err(|_| INVALID)?;
    h.update(input.as_bytes());
    Ok(h)
}
pub(super) fn receipt(key: &Key, actor: &str, digest: &str) -> Result<String> {
    let data = format!("chat-message-retry:v1:{actor}:{digest}");
    let bytes = mac(&key.retry, &data)?.finalize().into_bytes();
    Ok(format!("chat-hmac-v{}:{}", key.version, hex(&bytes)))
}
fn tag(key: &Key, context: &str, cipher: &str) -> Result<Hmac<Sha256>> {
    mac(
        &key.authentication,
        &format!("chat-content-auth:v1:{}:{context}:{cipher}", key.version),
    )
}
fn check(context: &str) -> Result<()> {
    if !(1..=500).contains(&context.chars().count()) || context.contains(['\0', '\u{1f}']) {
        return Err(INVALID);
    }
    Ok(())
}
pub(super) fn encrypt(key: &Key, context: &str, text: &str) -> Result<String> {
    check(context)?;
    if text.contains('\0') {
        return Err(INVALID);
    }
    let alg = SymmetricKeyAlgorithm::AES256;
    let mut rng = rand::thread_rng();
    let session = alg.new_session_key(&mut rng);
    let s2k = StringToKey::new_iterated(&mut rng, HashAlgorithm::Sha256, 112);
    let esk =
        SymKeyEncryptedSessionKey::encrypt_v4(&key.encryption.as_str().into(), &session, s2k, alg)
            .map_err(|_| INVALID)?;
    // A text-mode header without line ending normalization preserves old
    // message bytes (including multiline drafts) and matches pgp_sym_decrypt.
    let header = LiteralDataHeader::new(DataMode::Text);
    let len =
        u32::try_from(header.write_len() + context.len() + 1 + text.len()).map_err(|_| INVALID)?;
    let mut packet = Zeroizing::new(Vec::new());
    PacketHeader::new_fixed(Tag::LiteralData, len)
        .to_writer(&mut *packet)
        .map_err(|_| INVALID)?;
    header.to_writer(&mut *packet).map_err(|_| INVALID)?;
    packet.extend_from_slice(context.as_bytes());
    packet.push(31);
    packet.extend_from_slice(text.as_bytes());
    let encrypted =
        SymEncryptedProtectedData::encrypt_seipdv1(&mut rng, alg, session.as_ref(), &packet)
            .map_err(|_| INVALID)?;
    let mut data = Vec::new();
    esk.to_writer_with_header(&mut data).map_err(|_| INVALID)?;
    encrypted
        .to_writer_with_header(&mut data)
        .map_err(|_| INVALID)?;
    let cipher = hex(&data);
    let auth = hex(&tag(key, context, &cipher)?.finalize().into_bytes());
    Ok(format!("chat-v{}:{cipher}:{auth}", key.version))
}
pub(super) fn decrypt(keys: &[Key], context: &str, ciphertext: &str) -> Result<String> {
    check(context)?;
    let mut fields = ciphertext.strip_prefix("chat-v").ok_or(INVALID)?.split(':');
    let version = fields.next().ok_or(INVALID)?;
    let cipher = fields.next().ok_or(INVALID)?;
    let auth = fields.next().ok_or(INVALID)?;
    if fields.next().is_some()
        || auth.len() != 64
        || version.starts_with('0')
        || !version.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(INVALID);
    }
    let number = version.parse::<i32>().map_err(|_| INVALID)?;
    let key = keys.iter().find(|k| k.version == number).ok_or(INVALID)?;
    tag(key, context, cipher)?
        .verify_slice(&decode(auth)?)
        .map_err(|_| INVALID)?;
    let raw = decode(cipher)?;
    let encrypted = Message::from_bytes(&raw[..]).map_err(|_| INVALID)?;
    let mut msg = encrypted
        .decrypt_with_password(&key.encryption.as_str().into())
        .map_err(|_| INVALID)?;
    if !msg.is_literal() {
        return Err(INVALID);
    }
    let payload = Zeroizing::new(msg.as_data_string().map_err(|_| INVALID)?);
    payload
        .strip_prefix(context)
        .and_then(|v| v.strip_prefix('\u{1f}'))
        .map(str::to_owned)
        .ok_or(INVALID)
}
