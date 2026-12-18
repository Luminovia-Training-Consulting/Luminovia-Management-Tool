use aes_gcm::{Aes128Gcm, KeyInit, Nonce, aead::Aead};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use getrandom::{SysRng, rand_core::UnwrapErr};
use hkdf::Hkdf;
use p256::elliptic_curve::Generate;
use p256::elliptic_curve::sec1::ToSec1Point;
use p256::{PublicKey, Sec1Point, SecretKey, ecdh::diffie_hellman};
use sha2::Sha256;
use zeroize::Zeroizing;

const MAX_PAYLOAD: usize = 3993;
const RECORD_SIZE: u32 = 4096;

pub fn encrypt(p256dh: &str, auth: &str, payload: &[u8]) -> Result<Vec<u8>, ()> {
    if payload.is_empty() || payload.len() > MAX_PAYLOAD || p256dh.len() != 87 || auth.len() != 22 {
        return Err(());
    }
    let ua_bytes = URL_SAFE_NO_PAD.decode(p256dh).map_err(|_| ())?;
    let auth_bytes = Zeroizing::new(URL_SAFE_NO_PAD.decode(auth).map_err(|_| ())?);
    if ua_bytes.len() != 65 || auth_bytes.len() != 16 || ua_bytes[0] != 4 {
        return Err(());
    }
    let ua_point = Sec1Point::from_bytes(&ua_bytes).map_err(|_| ())?;
    let ua_key = PublicKey::from_sec1_bytes(ua_point.as_bytes()).map_err(|_| ())?;
    let ephemeral = SecretKey::generate_from_rng(&mut UnwrapErr(SysRng));
    let as_public = ephemeral.public_key().to_sec1_point(false);
    let shared = diffie_hellman(ephemeral.to_nonzero_scalar(), ua_key.as_affine());

    let mut key_info = b"WebPush: info\x00".to_vec();
    key_info.extend_from_slice(&ua_bytes);
    key_info.extend_from_slice(as_public.as_bytes());
    let auth_hkdf = Hkdf::<Sha256>::new(Some(&auth_bytes), shared.raw_secret_bytes());
    let mut ikm = Zeroizing::new([0u8; 32]);
    auth_hkdf.expand(&key_info, &mut ikm[..]).map_err(|_| ())?;

    let mut salt = [0u8; 16];
    getrandom::fill(&mut salt).map_err(|_| ())?;
    let content_hkdf = Hkdf::<Sha256>::new(Some(&salt), &ikm[..]);
    let mut cek = Zeroizing::new([0u8; 16]);
    let mut nonce = Zeroizing::new([0u8; 12]);
    content_hkdf
        .expand(b"Content-Encoding: aes128gcm\x00", &mut cek[..])
        .map_err(|_| ())?;
    content_hkdf
        .expand(b"Content-Encoding: nonce\x00", &mut nonce[..])
        .map_err(|_| ())?;

    let mut plaintext = Zeroizing::new(Vec::with_capacity(payload.len() + 1));
    plaintext.extend_from_slice(payload);
    plaintext.push(2); // final record delimiter
    let cipher = Aes128Gcm::new_from_slice(&cek[..]).map_err(|_| ())?;
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&nonce[..]), plaintext.as_slice())
        .map_err(|_| ())?;

    let mut body = Vec::with_capacity(21 + 65 + ciphertext.len());
    body.extend_from_slice(&salt);
    body.extend_from_slice(&RECORD_SIZE.to_be_bytes());
    body.push(65);
    body.extend_from_slice(as_public.as_bytes());
    body.extend_from_slice(&ciphertext);
    Ok(body)
}
