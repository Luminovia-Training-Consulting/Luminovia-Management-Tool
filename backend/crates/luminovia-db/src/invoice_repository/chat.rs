//! Conversation bodies are only passed here after checking room and message
//! visibility. Keep key material out of user sessions and clear it per request.
use super::{InvoiceRepository, ReadError};

use moka::future::Cache;
use sqlx::{
    PgConnection, PgPool, Row,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::OnceCell;
use zeroize::{ZeroizeOnDrop, Zeroizing};
mod envelope {
    //! Versioned envelope compatible with the existing text, S2K and SEIPDv1
    //! packets (both legacy rPGP 0.22.1 and PostgreSQL pgcrypto ciphertexts).
    //! Verify the outer context MAC before decoding any OpenPGP packets.
    use super::{INVALID, Key, Result, S2kCache, S2kCacheKey};
    use aes::{Aes128, Aes192, Aes256};
    use cfb_mode::{Decryptor, Encryptor, cipher::KeyIvInit};
    use hmac::{Hmac, KeyInit, Mac};
    use luminovia_domain::hex::encode_lower;
    use sha1::Sha1;
    use sha2::{Digest, Sha256, Sha384, Sha512};
    use std::{borrow::Cow, sync::Mutex};
    use subtle::ConstantTimeEq;
    use zeroize::{Zeroize, Zeroizing};

    const TAG_SKESK: u8 = 3;
    const TAG_LITERAL: u8 = 11;
    const TAG_SEIPD: u8 = 18;

    const ALG_AES128: u8 = 7;
    const ALG_AES192: u8 = 8;
    const ALG_AES256: u8 = 9;

    const HASH_SHA1: u8 = 2;
    const HASH_SHA256: u8 = 8;
    const HASH_SHA384: u8 = 9;
    const HASH_SHA512: u8 = 10;

    const S2K_SIMPLE: u8 = 0;
    const S2K_SALTED: u8 = 1;
    const S2K_ITERATED_SALTED: u8 = 3;
    const S2K_CODED_COUNT: u8 = 112; // 131,072 bytes, matching previous rPGP default.
    const S2K_CHUNK_BYTES: usize = 4096;

    const AES_BLOCK_LEN: usize = 16;
    const SEIPD_PREFIX_LEN: usize = AES_BLOCK_LEN + 2;
    const MDC_LEN: usize = 22;
    const MDC_HEADER: [u8; 2] = [0xD3, 0x14];

    fn decode(s: &str) -> Result<Vec<u8>> {
        luminovia_domain::hex::decode_lower(s)
            .filter(|b| !b.is_empty())
            .ok_or(INVALID)
    }

    fn hex_nibble(b: u8) -> Result<u8> {
        match b {
            b'0'..=b'9' => Ok(b - b'0'),
            b'a'..=b'f' => Ok(b - b'a' + 10),
            _ => Err(INVALID),
        }
    }

    pub(super) fn decode_32(s: &str) -> Result<[u8; 32]> {
        let bytes = s.as_bytes();
        if bytes.len() != 64 {
            return Err(INVALID);
        }
        let mut out = [0u8; 32];
        for (dst, pair) in out.iter_mut().zip(bytes.as_chunks::<2>().0) {
            *dst = (hex_nibble(pair[0])? << 4) | hex_nibble(pair[1])?;
        }
        Ok(out)
    }

    pub(super) fn receipt(key: &Key, actor: &str, digest: &str) -> Result<String> {
        let mut h = Hmac::<Sha256>::new_from_slice(&key.retry_bytes).map_err(|_| INVALID)?;
        h.update(b"chat-message-retry:v1:");
        h.update(actor.as_bytes());
        h.update(b":");
        h.update(digest.as_bytes());
        let bytes = h.finalize().into_bytes();
        Ok(format!(
            "chat-hmac-v{}:{}",
            key.version_text,
            encode_lower(&bytes)
        ))
    }

    fn tag(key: &Key, context: &str, cipher: &str) -> Result<Hmac<Sha256>> {
        let mut h = Hmac::<Sha256>::new_from_slice(&key.auth_bytes).map_err(|_| INVALID)?;
        h.update(b"chat-content-auth:v1:");
        h.update(key.version_text.as_bytes());
        h.update(b":");
        h.update(context.as_bytes());
        h.update(b":");
        h.update(cipher.as_bytes());
        Ok(h)
    }

    fn check(context: &str) -> Result<()> {
        if !(1..=500).contains(&context.chars().count()) || context.contains(['\0', '\u{1f}']) {
            return Err(INVALID);
        }
        Ok(())
    }

    fn key_len(alg: u8) -> Result<usize> {
        match alg {
            ALG_AES128 => Ok(16),
            ALG_AES192 => Ok(24),
            ALG_AES256 => Ok(32),
            _ => Err(INVALID),
        }
    }

    fn take_u8(input: &mut &[u8]) -> Result<u8> {
        let (&first, rest) = input.split_first().ok_or(INVALID)?;
        *input = rest;
        Ok(first)
    }

    fn take_bytes<'a>(input: &mut &'a [u8], len: usize) -> Result<&'a [u8]> {
        if input.len() < len {
            return Err(INVALID);
        }
        let (head, tail) = input.split_at(len);
        *input = tail;
        Ok(head)
    }

    fn write_new_packet_header(out: &mut Vec<u8>, packet_tag: u8, len: usize) -> Result<()> {
        out.push(0xC0 | packet_tag);
        if len < 192 {
            out.push(len as u8);
        } else if len <= 8383 {
            let adj = len - 192;
            out.push(((adj >> 8) as u8) + 192);
            out.push((adj & 0xFF) as u8);
        } else {
            out.push(255);
            out.extend_from_slice(&u32::try_from(len).map_err(|_| INVALID)?.to_be_bytes());
        }
        Ok(())
    }

    fn read_packet<'a>(input: &mut &'a [u8]) -> Result<(u8, Cow<'a, [u8]>)> {
        let b0 = take_u8(input)?;
        if (b0 & 0x80) == 0 {
            return Err(INVALID);
        }
        if (b0 & 0x40) != 0 {
            let packet_tag = b0 & 0x3F;
            let mut body = Vec::new();
            loop {
                let l0 = take_u8(input)?;
                let len = match l0 {
                    0..=191 => usize::from(l0),
                    192..=223 => {
                        let l1 = take_u8(input)?;
                        ((usize::from(l0) - 192) << 8) + usize::from(l1) + 192
                    }
                    255 => {
                        let bytes: [u8; 4] =
                            take_bytes(input, 4)?.try_into().map_err(|_| INVALID)?;
                        usize::try_from(u32::from_be_bytes(bytes)).map_err(|_| INVALID)?
                    }
                    224..=254 => {
                        let chunk_len = 1usize.checked_shl(u32::from(l0 & 0x1F)).ok_or(INVALID)?;
                        body.extend_from_slice(take_bytes(input, chunk_len)?);
                        continue;
                    }
                };
                let chunk = take_bytes(input, len)?;
                if body.is_empty() {
                    return Ok((packet_tag, Cow::Borrowed(chunk)));
                }
                body.extend_from_slice(chunk);
                return Ok((packet_tag, Cow::Owned(body)));
            }
        }
        let packet_tag = (b0 >> 2) & 0x0F;
        let len = match b0 & 0x03 {
            0 => usize::from(take_u8(input)?),
            1 => {
                let bytes: [u8; 2] = take_bytes(input, 2)?.try_into().map_err(|_| INVALID)?;
                usize::from(u16::from_be_bytes(bytes))
            }
            2 => {
                let bytes: [u8; 4] = take_bytes(input, 4)?.try_into().map_err(|_| INVALID)?;
                usize::try_from(u32::from_be_bytes(bytes)).map_err(|_| INVALID)?
            }
            _ => input.len(),
        };
        Ok((packet_tag, Cow::Borrowed(take_bytes(input, len)?)))
    }

    #[derive(Clone, Copy)]
    enum S2k<'a> {
        Simple {
            hash_alg: u8,
        },
        Salted {
            hash_alg: u8,
            salt: &'a [u8],
        },
        IteratedAndSalted {
            hash_alg: u8,
            salt: &'a [u8],
            coded_count: u8,
        },
    }

    impl S2k<'_> {
        fn hash_alg(self) -> u8 {
            match self {
                Self::Simple { hash_alg }
                | Self::Salted { hash_alg, .. }
                | Self::IteratedAndSalted { hash_alg, .. } => hash_alg,
            }
        }
    }

    fn parse_s2k<'a>(input: &mut &'a [u8]) -> Result<S2k<'a>> {
        let s2k_type = take_u8(input)?;
        let hash_alg = take_u8(input)?;
        if !matches!(
            hash_alg,
            HASH_SHA1 | HASH_SHA256 | HASH_SHA384 | HASH_SHA512
        ) {
            return Err(INVALID);
        }
        match s2k_type {
            S2K_SIMPLE => Ok(S2k::Simple { hash_alg }),
            S2K_SALTED => Ok(S2k::Salted {
                hash_alg,
                salt: take_bytes(input, 8)?,
            }),
            S2K_ITERATED_SALTED => Ok(S2k::IteratedAndSalted {
                hash_alg,
                salt: take_bytes(input, 8)?,
                coded_count: take_u8(input)?,
            }),
            _ => Err(INVALID),
        }
    }

    enum S2kChunk {
        Stack {
            buf: Box<Zeroizing<[u8; S2K_CHUNK_BYTES]>>,
            len: usize,
        },
        Heap(Zeroizing<Vec<u8>>),
    }

    impl S2kChunk {
        fn build(salt: &[u8], passphrase: &[u8]) -> Result<Self> {
            let data_size = salt.len().checked_add(passphrase.len()).ok_or(INVALID)?;
            if data_size == 0 {
                return Err(INVALID);
            }
            if data_size <= S2K_CHUNK_BYTES {
                let reps = S2K_CHUNK_BYTES / data_size;
                let len = reps * data_size;
                let mut buf = Box::new(Zeroizing::new([0u8; S2K_CHUNK_BYTES]));
                let mut offset = 0;
                for _ in 0..reps {
                    buf[offset..offset + salt.len()].copy_from_slice(salt);
                    offset += salt.len();
                    buf[offset..offset + passphrase.len()].copy_from_slice(passphrase);
                    offset += passphrase.len();
                }
                Ok(Self::Stack { buf, len })
            } else {
                let mut vec = Zeroizing::new(Vec::with_capacity(data_size));
                vec.extend_from_slice(salt);
                vec.extend_from_slice(passphrase);
                Ok(Self::Heap(vec))
            }
        }

        fn as_slice(&self) -> &[u8] {
            match self {
                Self::Stack { buf, len } => &buf[..*len],
                Self::Heap(vec) => vec.as_slice(),
            }
        }
    }

    impl S2kCacheKey {
        fn from_s2k(version: i32, sym_key_len: usize, spec: S2k<'_>) -> Result<Self> {
            let out_len = u8::try_from(sym_key_len).map_err(|_| INVALID)?;
            let (s2k_type, hash_alg, coded_count, salt) = match spec {
                S2k::Simple { hash_alg } => (S2K_SIMPLE, hash_alg, 0, [0u8; 8]),
                S2k::Salted { hash_alg, salt } => (
                    S2K_SALTED,
                    hash_alg,
                    0,
                    salt.try_into().map_err(|_| INVALID)?,
                ),
                S2k::IteratedAndSalted {
                    hash_alg,
                    salt,
                    coded_count,
                } => (
                    S2K_ITERATED_SALTED,
                    hash_alg,
                    coded_count,
                    salt.try_into().map_err(|_| INVALID)?,
                ),
            };
            Ok(Self {
                version,
                out_len,
                s2k_type,
                hash_alg,
                coded_count,
                salt,
            })
        }
    }

    fn hash_s2k_round<D: Digest>(
        round: usize,
        spec: S2k<'_>,
        passphrase: &[u8],
        chunk: Option<&S2kChunk>,
        out: &mut [u8],
    ) -> Result<usize> {
        let mut hasher = D::new();
        for _ in 0..round {
            hasher.update([0u8]);
        }
        match spec {
            S2k::Simple { .. } => hasher.update(passphrase),
            S2k::Salted { salt, .. } => {
                hasher.update(salt);
                hasher.update(passphrase);
            }
            S2k::IteratedAndSalted {
                salt, coded_count, ..
            } => {
                let data_size = salt.len().checked_add(passphrase.len()).ok_or(INVALID)?;
                if data_size == 0 {
                    return Err(INVALID);
                }
                let decoded = (16usize + usize::from(coded_count & 15))
                    .checked_shl(u32::from(coded_count >> 4) + 6)
                    .ok_or(INVALID)?;
                let mut remaining = decoded.max(data_size);
                let bytes = chunk.ok_or(INVALID)?.as_slice();
                while remaining >= bytes.len() {
                    hasher.update(bytes);
                    remaining -= bytes.len();
                }
                if remaining > 0 {
                    hasher.update(&bytes[..remaining]);
                }
            }
        }
        let mut digest = hasher.finalize();
        let take = out.len().min(digest.len());
        out[..take].copy_from_slice(&digest[..take]);
        digest[..].zeroize();
        Ok(take)
    }

    fn derive_s2k_key(
        spec: S2k<'_>,
        passphrase: &[u8],
        out_len: usize,
    ) -> Result<Zeroizing<[u8; 32]>> {
        if out_len > 32 {
            return Err(INVALID);
        }
        let chunk = match spec {
            S2k::IteratedAndSalted { salt, .. } => Some(S2kChunk::build(salt, passphrase)?),
            S2k::Simple { .. } | S2k::Salted { .. } => None,
        };
        let mut out = Zeroizing::new([0u8; 32]);
        let mut written = 0usize;
        let mut round = 0usize;
        while written < out_len {
            let target = &mut out[written..out_len];
            let take = match spec.hash_alg() {
                HASH_SHA1 => {
                    hash_s2k_round::<Sha1>(round, spec, passphrase, chunk.as_ref(), target)?
                }
                HASH_SHA256 => {
                    hash_s2k_round::<Sha256>(round, spec, passphrase, chunk.as_ref(), target)?
                }
                HASH_SHA384 => {
                    hash_s2k_round::<Sha384>(round, spec, passphrase, chunk.as_ref(), target)?
                }
                HASH_SHA512 => {
                    hash_s2k_round::<Sha512>(round, spec, passphrase, chunk.as_ref(), target)?
                }
                _ => return Err(INVALID),
            };
            written += take;
            round += 1;
        }
        Ok(out)
    }

    fn derive_or_cached_s2k_key(
        key: &Key,
        spec: S2k<'_>,
        sym_key_len: usize,
        s2k_cache: Option<&Mutex<S2kCache>>,
    ) -> Result<Zeroizing<[u8; 32]>> {
        let Some(cache) = s2k_cache else {
            return derive_s2k_key(spec, key.encryption.as_bytes(), sym_key_len);
        };
        let cache_key = S2kCacheKey::from_s2k(key.version, sym_key_len, spec)?;
        if let Some(hit) = cache.lock().ok().and_then(|guard| guard.get(&cache_key)) {
            return Ok(hit);
        }
        let derived = derive_s2k_key(spec, key.encryption.as_bytes(), sym_key_len)?;
        if let Ok(mut guard) = cache.lock() {
            let mut copy = Zeroizing::new([0u8; 32]);
            copy[..sym_key_len].copy_from_slice(&derived[..sym_key_len]);
            guard.insert(cache_key, copy);
        }
        Ok(derived)
    }

    fn cfb_encrypt(alg: u8, key: &[u8], buf: &mut [u8]) -> Result<()> {
        let iv = [0u8; AES_BLOCK_LEN];
        match alg {
            ALG_AES128 => Encryptor::<Aes128>::new_from_slices(key, &iv)
                .map_err(|_| INVALID)?
                .encrypt(buf),
            ALG_AES192 => Encryptor::<Aes192>::new_from_slices(key, &iv)
                .map_err(|_| INVALID)?
                .encrypt(buf),
            ALG_AES256 => Encryptor::<Aes256>::new_from_slices(key, &iv)
                .map_err(|_| INVALID)?
                .encrypt(buf),
            _ => return Err(INVALID),
        }
        Ok(())
    }

    fn cfb_decrypt(alg: u8, key: &[u8], buf: &mut [u8]) -> Result<()> {
        let iv = [0u8; AES_BLOCK_LEN];
        match alg {
            ALG_AES128 => Decryptor::<Aes128>::new_from_slices(key, &iv)
                .map_err(|_| INVALID)?
                .decrypt(buf),
            ALG_AES192 => Decryptor::<Aes192>::new_from_slices(key, &iv)
                .map_err(|_| INVALID)?
                .decrypt(buf),
            ALG_AES256 => Decryptor::<Aes256>::new_from_slices(key, &iv)
                .map_err(|_| INVALID)?
                .decrypt(buf),
            _ => return Err(INVALID),
        }
        Ok(())
    }

    pub(super) fn encrypt(key: &Key, context: &str, text: &str) -> Result<String> {
        check(context)?;
        if text.contains('\0') {
            return Err(INVALID);
        }
        let mut session_key = Zeroizing::new([0u8; 32]);
        let mut salt = [0u8; 8];
        let mut prefix_rand = Zeroizing::new([0u8; AES_BLOCK_LEN]);
        getrandom::fill(&mut *session_key).map_err(|_| INVALID)?;
        getrandom::fill(&mut salt).map_err(|_| INVALID)?;
        getrandom::fill(&mut *prefix_rand).map_err(|_| INVALID)?;

        let s2k = S2k::IteratedAndSalted {
            hash_alg: HASH_SHA256,
            salt: &salt,
            coded_count: S2K_CODED_COUNT,
        };
        let kek = derive_s2k_key(s2k, key.encryption.as_bytes(), 32)?;

        let mut wrapped_session = Zeroizing::new([0u8; 33]);
        wrapped_session[0] = ALG_AES256;
        wrapped_session[1..].copy_from_slice(&*session_key);
        cfb_encrypt(ALG_AES256, &kek[..], &mut *wrapped_session)?;

        let mut skesk_body = Vec::with_capacity(4 + salt.len() + 1 + wrapped_session.len());
        skesk_body.extend_from_slice(&[4, ALG_AES256, S2K_ITERATED_SALTED, HASH_SHA256]);
        skesk_body.extend_from_slice(&salt);
        skesk_body.push(S2K_CODED_COUNT);
        skesk_body.extend_from_slice(&*wrapped_session);

        // A text-mode header without line ending normalization preserves old
        // message bytes (including multiline drafts) and matches pgp_sym_decrypt.
        let literal_body_len = 6 + context.len() + 1 + text.len();
        let mut seipd_plain = Zeroizing::new(Vec::with_capacity(
            SEIPD_PREFIX_LEN + 6 + literal_body_len + MDC_LEN,
        ));
        seipd_plain.extend_from_slice(&*prefix_rand);
        seipd_plain.extend_from_slice(&prefix_rand[AES_BLOCK_LEN - 2..]);
        write_new_packet_header(&mut seipd_plain, TAG_LITERAL, literal_body_len)?;
        seipd_plain.extend_from_slice(&[b't', 0, 0, 0, 0, 0]);
        seipd_plain.extend_from_slice(context.as_bytes());
        seipd_plain.push(31);
        seipd_plain.extend_from_slice(text.as_bytes());
        seipd_plain.extend_from_slice(&MDC_HEADER);
        let mdc = Sha1::digest(&seipd_plain);
        seipd_plain.extend_from_slice(&mdc);
        cfb_encrypt(ALG_AES256, &*session_key, &mut seipd_plain)?;

        let mut data = Vec::with_capacity(6 + skesk_body.len() + 7 + seipd_plain.len());
        write_new_packet_header(&mut data, TAG_SKESK, skesk_body.len())?;
        data.extend_from_slice(&skesk_body);
        write_new_packet_header(&mut data, TAG_SEIPD, 1 + seipd_plain.len())?;
        data.push(1);
        data.extend_from_slice(&seipd_plain);

        let cipher = encode_lower(&data);
        let auth = encode_lower(&tag(key, context, &cipher)?.finalize().into_bytes());
        Ok(format!("chat-v{}:{cipher}:{auth}", key.version))
    }

    enum InnerBody<'a> {
        Borrowed(&'a [u8]),
        Owned(Zeroizing<Vec<u8>>),
    }

    impl InnerBody<'_> {
        fn as_slice(&self) -> &[u8] {
            match self {
                Self::Borrowed(bytes) => bytes,
                Self::Owned(bytes) => bytes.as_slice(),
            }
        }
    }

    pub(super) fn decrypt(
        keys: &[Key],
        context: &str,
        ciphertext: &str,
        s2k_cache: Option<&Mutex<S2kCache>>,
    ) -> Result<String> {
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
        let auth_bytes = decode_32(auth)?;
        tag(key, context, cipher)?
            .verify_slice(&auth_bytes)
            .map_err(|_| INVALID)?;

        let raw = decode(cipher)?;
        let mut cursor = raw.as_slice();
        let (skesk_tag, skesk_body) = read_packet(&mut cursor)?;
        let (seipd_tag, seipd_body) = read_packet(&mut cursor)?;
        if skesk_tag != TAG_SKESK || seipd_tag != TAG_SEIPD || !cursor.is_empty() {
            return Err(INVALID);
        }

        let mut skesk = skesk_body.as_ref();
        if take_u8(&mut skesk)? != 4 {
            return Err(INVALID);
        }
        let sym_alg = take_u8(&mut skesk)?;
        let sym_key_len = key_len(sym_alg)?;
        let s2k = parse_s2k(&mut skesk)?;
        let kek = derive_or_cached_s2k_key(key, s2k, sym_key_len, s2k_cache)?;

        let (session_alg, session_key_len, session_key) = if skesk.is_empty() {
            (sym_alg, sym_key_len, kek)
        } else {
            if skesk.len() < 2 || skesk.len() > 33 {
                return Err(INVALID);
            }
            let mut decrypted = Zeroizing::new([0u8; 33]);
            let dec_slice = &mut decrypted[..skesk.len()];
            dec_slice.copy_from_slice(skesk);
            cfb_decrypt(sym_alg, &kek[..sym_key_len], dec_slice)?;
            let inner_alg = dec_slice[0];
            let inner_len = key_len(inner_alg)?;
            if dec_slice.len() != 1 + inner_len {
                return Err(INVALID);
            }
            let mut session = Zeroizing::new([0u8; 32]);
            session[..inner_len].copy_from_slice(&dec_slice[1..]);
            (inner_alg, inner_len, session)
        };

        if seipd_body.first() != Some(&1) || seipd_body.len() < 1 + SEIPD_PREFIX_LEN + MDC_LEN {
            return Err(INVALID);
        }
        let mut plain = Zeroizing::new(seipd_body[1..].to_vec());
        cfb_decrypt(session_alg, &session_key[..session_key_len], &mut plain)?;

        // Verify MDC in constant time without a quick-check oracle (RFC 9580 §5.13.1).
        let mdc_start = plain.len() - MDC_LEN;
        let expected_mdc = Sha1::digest(&plain[..mdc_start + 2]);
        let mdc_ok = plain[mdc_start..mdc_start + 2].ct_eq(&MDC_HEADER)
            & expected_mdc.as_slice().ct_eq(&plain[mdc_start + 2..]);
        if !bool::from(mdc_ok) {
            return Err(INVALID);
        }

        let mut inner = &plain[SEIPD_PREFIX_LEN..mdc_start];
        let (inner_tag, inner_body) = read_packet(&mut inner)?;
        let inner_body = match inner_body {
            Cow::Borrowed(bytes) => InnerBody::Borrowed(bytes),
            Cow::Owned(bytes) => InnerBody::Owned(Zeroizing::new(bytes)),
        };
        if inner_tag != TAG_LITERAL || !inner.is_empty() {
            return Err(INVALID);
        }
        let inner_bytes = inner_body.as_slice();
        if inner_bytes.len() < 6 || !matches!(inner_bytes[0], b't' | b'u' | b'b') {
            return Err(INVALID);
        }
        let data_offset = 6 + usize::from(inner_bytes[1]);
        if inner_bytes.len() < data_offset {
            return Err(INVALID);
        }
        let payload = std::str::from_utf8(&inner_bytes[data_offset..]).map_err(|_| INVALID)?;
        payload
            .strip_prefix(context)
            .and_then(|v| v.strip_prefix('\u{1f}'))
            .map(str::to_owned)
            .ok_or(INVALID)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        const CONTEXT: &str = "message:test-id:room-1:body";
        const SAMPLE_TEXT: &str = "Hallo Welt!\nZeile 2 mit Umlauten äöüß & 🚀";
        const RPGP_0_22_1_VECTOR: &str = "chat-v1:c32e0409030893d9ad21642da9eb700614fa29ce31af54ff205544d6d41702b7433dcf29fba807807e432d1c9a1a1f09d27d01b80a26a2393703ac6c0c2dc20e3b16e7f3ce82ae2672d1f372799c29954fa50c7752c6e43e440235cdcc1228c816215452b3e407b534008a4625e5fe34c8aff6e7d2d996da73c87c2f3a4ee37d57b799d03784b319fa93290aa27883f1297c57bac6233ec1006bf0598ab782fdaade0ec34a5bbd08a24b5a966bbdbc:797bb681aa856b43f8bec8887adc33ecbbcc2cdf1df3b15c15a2de495478fb99";
        const PGCRYPTO_SHORT_VECTOR: &str = "chat-v1:c30d04090302474e3bc70e30ca9869d27d012e41d6ce4067ef21ea81e3308c80eed245c5454f4a31ce414ad9627f899b0ea4781133fbb1759bcf06e75aa1c67f0b1984c32b93d032d73fba483446bdddf89d058894dc7743169a2894d2745f6bad5dae796d8202085ce152aec5058475c9e67f97c5ea35a6124d2c8b0fc0f5f18d3c82c0b61b2fb95236408c0fc3:939fe7675edc6016bd9dbaf988be7b596e60d5b429ce3a74e0ef0845c2a656fa";
        const PGCRYPTO_EMPTY_VECTOR: &str = "chat-v1:c30d04090302a496749198e588286ed24d0151a6e23c3fe73ad9260ca904308a8a52bd06d0cfa1e7b987c27399837924e5288a893a7f6cb217f7991dc4d4d93b76a29954bcfd63dae3a30ff1bda956e07cf491982890b7db668fc5e3f0c6:2345ec4cc6fb0a39984afd193f04a2974a5c4542abb1026546a4b5302ff6930f";
        const PGCRYPTO_CRLF_VECTOR: &str = "chat-v1:c30d04090302a4be7536330b28e87ed2530113a2274c54fecebca80f2618374659d9bf8ded3471355c58329d8db47cd54a93e2e7b59a707d19f03275d5334c0d52cbf1379f5f1f41192c0f1381565f208ae8d9c2928557248bb1473ac9ca6c11d7ddb247:aa8eb0e242a8292e3c22a4ed597515cce92f8cd1398461d0657095e587a80318";

        fn test_key(version: i32) -> Key {
            Key::new(
                version,
                true,
                Zeroizing::new(
                    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".into(),
                ),
                "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210",
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            )
            .unwrap()
        }

        fn sign_raw(key: &Key, context: &str, raw: &[u8]) -> String {
            let cipher = encode_lower(raw);
            let auth = encode_lower(&tag(key, context, &cipher).unwrap().finalize().into_bytes());
            format!("chat-v{}:{cipher}:{auth}", key.version)
        }

        fn encrypt_custom_inner(
            key: &Key,
            context: &str,
            inner_tag: u8,
            inner_body: &[u8],
        ) -> String {
            let mut session_key = Zeroizing::new([0x42u8; 32]);
            let salt = [0x11u8; 8];
            let prefix_rand = [0x22u8; AES_BLOCK_LEN];
            let s2k = S2k::IteratedAndSalted {
                hash_alg: HASH_SHA256,
                salt: &salt,
                coded_count: S2K_CODED_COUNT,
            };
            let kek = derive_s2k_key(s2k, key.encryption.as_bytes(), 32).unwrap();
            let mut wrapped = [0u8; 33];
            wrapped[0] = ALG_AES256;
            wrapped[1..].copy_from_slice(&*session_key);
            cfb_encrypt(ALG_AES256, &kek[..], &mut wrapped).unwrap();

            let mut skesk_body = vec![4, ALG_AES256, S2K_ITERATED_SALTED, HASH_SHA256];
            skesk_body.extend_from_slice(&salt);
            skesk_body.push(S2K_CODED_COUNT);
            skesk_body.extend_from_slice(&wrapped);

            let mut seipd_plain = Vec::new();
            seipd_plain.extend_from_slice(&prefix_rand);
            seipd_plain.extend_from_slice(&prefix_rand[AES_BLOCK_LEN - 2..]);
            write_new_packet_header(&mut seipd_plain, inner_tag, inner_body.len()).unwrap();
            seipd_plain.extend_from_slice(inner_body);
            seipd_plain.extend_from_slice(&MDC_HEADER);
            let mdc = Sha1::digest(&seipd_plain);
            seipd_plain.extend_from_slice(&mdc);
            cfb_encrypt(ALG_AES256, &*session_key, &mut seipd_plain).unwrap();
            session_key.fill(0);

            let mut data = Vec::new();
            write_new_packet_header(&mut data, TAG_SKESK, skesk_body.len()).unwrap();
            data.extend_from_slice(&skesk_body);
            write_new_packet_header(&mut data, TAG_SEIPD, 1 + seipd_plain.len()).unwrap();
            data.push(1);
            data.extend_from_slice(&seipd_plain);
            sign_raw(key, context, &data)
        }

        #[test]
        fn roundtrips_various_payloads() {
            let key = test_key(1);
            let long_text = "x".repeat(12_000);
            for text in [
                "",
                "ascii",
                SAMPLE_TEXT,
                "line1\r\nline2\nline3",
                &long_text,
            ] {
                let enc = encrypt(&key, CONTEXT, text).unwrap();
                let dec = decrypt(std::slice::from_ref(&key), CONTEXT, &enc, None).unwrap();
                assert_eq!(dec, text);
            }
        }

        #[test]
        fn decrypts_legacy_rpgp_and_pgcrypto_vectors() {
            let key = test_key(1);
            assert_eq!(
                decrypt(
                    std::slice::from_ref(&key),
                    CONTEXT,
                    RPGP_0_22_1_VECTOR,
                    None
                )
                .unwrap(),
                SAMPLE_TEXT
            );
            assert_eq!(
                decrypt(
                    std::slice::from_ref(&key),
                    CONTEXT,
                    PGCRYPTO_SHORT_VECTOR,
                    None
                )
                .unwrap(),
                SAMPLE_TEXT
            );
            assert_eq!(
                decrypt(
                    std::slice::from_ref(&key),
                    CONTEXT,
                    PGCRYPTO_EMPTY_VECTOR,
                    None
                )
                .unwrap(),
                ""
            );
            assert_eq!(
                decrypt(
                    std::slice::from_ref(&key),
                    CONTEXT,
                    PGCRYPTO_CRLF_VECTOR,
                    None
                )
                .unwrap(),
                "a\r\nb\nc"
            );
        }

        #[test]
        fn decodes_partial_body_and_old_format_headers() {
            // New-format packet with 512-byte partial chunk (224 + 9 = 233) + final chunk (3 bytes).
            let mut partial = vec![0xC0 | TAG_SEIPD, 233];
            partial.extend(std::iter::repeat_n(0xAA, 512));
            partial.push(3);
            partial.extend_from_slice(&[1, 2, 3]);
            let mut cursor = partial.as_slice();
            let (pkt_tag, body) = read_packet(&mut cursor).unwrap();
            assert_eq!(pkt_tag, TAG_SEIPD);
            assert_eq!(body.len(), 515);
            assert_eq!(&body[512..], &[1, 2, 3]);
            assert!(cursor.is_empty());

            // Old-format 1-byte length header for Tag 3 (0x8C).
            let old = [0x8C, 2, 0x10, 0x20];
            let mut cursor = old.as_slice();
            let (pkt_tag, body) = read_packet(&mut cursor).unwrap();
            assert_eq!(pkt_tag, TAG_SKESK);
            assert_eq!(body.as_ref(), &[0x10, 0x20]);
            assert!(cursor.is_empty());
        }

        #[test]
        fn reuses_cached_s2k_key_and_bounds_cache_capacity() {
            let key = test_key(1);
            let cache = Mutex::new(S2kCache::new(4));
            for (vector, expected) in [
                (RPGP_0_22_1_VECTOR, SAMPLE_TEXT),
                (PGCRYPTO_SHORT_VECTOR, SAMPLE_TEXT),
                (PGCRYPTO_EMPTY_VECTOR, ""),
                (PGCRYPTO_CRLF_VECTOR, "a\r\nb\nc"),
            ] {
                assert_eq!(
                    decrypt(std::slice::from_ref(&key), CONTEXT, vector, Some(&cache)).unwrap(),
                    expected
                );
            }
            assert_eq!(cache.lock().unwrap().entries.len(), 4);
            assert_eq!(
                decrypt(
                    std::slice::from_ref(&key),
                    CONTEXT,
                    RPGP_0_22_1_VECTOR,
                    Some(&cache)
                )
                .unwrap(),
                SAMPLE_TEXT
            );
            assert_eq!(
                decrypt(
                    std::slice::from_ref(&key),
                    CONTEXT,
                    PGCRYPTO_SHORT_VECTOR,
                    Some(&cache)
                )
                .unwrap(),
                SAMPLE_TEXT
            );
            assert_eq!(cache.lock().unwrap().entries.len(), 4);

            for spec in [
                S2k::Simple {
                    hash_alg: HASH_SHA256,
                },
                S2k::Salted {
                    hash_alg: HASH_SHA1,
                    salt: &[1u8; 8],
                },
            ] {
                let uncached = derive_s2k_key(spec, key.encryption.as_bytes(), 32).unwrap();
                let cached = derive_or_cached_s2k_key(&key, spec, 32, Some(&cache)).unwrap();
                assert_eq!(&cached[..], &uncached[..]);
                let guard = cache.lock().unwrap();
                assert_eq!(guard.entries.len(), 4);
                assert_eq!(guard.order.len(), 4);
            }
        }

        #[test]
        fn decode_32_rejects_invalid_and_uppercase_hex() {
            assert_eq!(decode_32(&"0a".repeat(32)).unwrap(), [0x0au8; 32]);
            assert!(decode_32(&"0A".repeat(32)).is_err());
            assert!(decode_32(&"0a".repeat(31)).is_err());
            assert!(decode_32(&"0a".repeat(33)).is_err());
            assert!(decode_32(&"zz".repeat(32)).is_err());
        }

        #[test]
        fn rejects_tampered_and_malformed_envelopes() {
            let key = test_key(1);
            let enc = encrypt(&key, CONTEXT, SAMPLE_TEXT).unwrap();
            let parts: Vec<&str> = enc.split(':').collect();
            assert_eq!(parts.len(), 3);

            // Wrong key version.
            assert!(decrypt(&[test_key(2)], CONTEXT, &enc, None).is_err());
            // Wrong context.
            assert!(
                decrypt(
                    std::slice::from_ref(&key),
                    "message:other:room-1:body",
                    &enc,
                    None
                )
                .is_err()
            );
            // Tampered outer MAC.
            let bad_mac_char = if parts[2].ends_with('0') { '1' } else { '0' };
            let bad_mac = format!(
                "{}:{}:{}{}",
                parts[0],
                parts[1],
                &parts[2][..63],
                bad_mac_char
            );
            assert!(decrypt(std::slice::from_ref(&key), CONTEXT, &bad_mac, None).is_err());

            // Tampered SEIPD byte with recomputed outer MAC must fail MDC check.
            let mut raw = decode(parts[1]).unwrap();
            *raw.last_mut().unwrap() ^= 0x01;
            let bad_mdc = sign_raw(&key, CONTEXT, &raw);
            assert!(decrypt(std::slice::from_ref(&key), CONTEXT, &bad_mdc, None).is_err());

            // Truncated packet with recomputed outer MAC.
            let raw_orig = decode(parts[1]).unwrap();
            let truncated = sign_raw(&key, CONTEXT, &raw_orig[..raw_orig.len() - 5]);
            assert!(decrypt(std::slice::from_ref(&key), CONTEXT, &truncated, None).is_err());

            // Trailing garbage after SEIPD packet with recomputed outer MAC.
            let mut trailing = raw_orig;
            trailing.push(0x00);
            let bad_trailing = sign_raw(&key, CONTEXT, &trailing);
            assert!(decrypt(std::slice::from_ref(&key), CONTEXT, &bad_trailing, None).is_err());

            // Non-SEIPD Tag 9 packet.
            let tag9 = [0xC9, 2, 0x01, 0x02];
            assert!(
                decrypt(
                    std::slice::from_ref(&key),
                    CONTEXT,
                    &sign_raw(&key, CONTEXT, &tag9),
                    None
                )
                .is_err()
            );

            // Non-literal inner packet (e.g. compressed Tag 8).
            let non_literal = encrypt_custom_inner(&key, CONTEXT, 8, &[0, 1, 2]);
            assert!(decrypt(std::slice::from_ref(&key), CONTEXT, &non_literal, None).is_err());

            // Invalid UTF-8 in inner literal data packet.
            let mut bad_utf8 = vec![b't', 0, 0, 0, 0, 0];
            bad_utf8.extend_from_slice(CONTEXT.as_bytes());
            bad_utf8.push(31);
            bad_utf8.extend_from_slice(&[0xFF, 0xFE]);
            let invalid_utf8 = encrypt_custom_inner(&key, CONTEXT, TAG_LITERAL, &bad_utf8);
            assert!(decrypt(std::slice::from_ref(&key), CONTEXT, &invalid_utf8, None).is_err());

            // NUL byte rejected on encrypt for both plaintext and context.
            assert!(encrypt(&key, CONTEXT, "a\0b").is_err());
            assert!(encrypt(&key, "ctx\0id", "ok").is_err());
        }
    }
}
mod login_dao;
mod wire_read_dao;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const UNAVAILABLE: ReadError = ReadError::Unavailable;
const KEY_CACHE_TTL: Duration = Duration::from_secs(30);
const S2K_CACHE_CAPACITY: usize = 4096;
const SEARCH_BATCH_SIZE: usize = 100;
const SEARCH_BUFFER_MAX_BYTES: usize = 16 * 1024 * 1024;

#[derive(ZeroizeOnDrop)]
struct Key {
    version: i32,
    active: bool,
    encryption: Zeroizing<String>,
    auth_bytes: [u8; 32],
    retry_bytes: [u8; 32],
    version_text: String,
}

impl Key {
    fn new(
        version: i32,
        active: bool,
        encryption: Zeroizing<String>,
        authentication: &str,
        retry: &str,
    ) -> Result<Self> {
        if version < 1
            || encryption.len() != 64
            || !encryption
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err(INVALID);
        }
        let auth_bytes = envelope::decode_32(authentication)?;
        let retry_bytes = envelope::decode_32(retry)?;
        Ok(Self {
            version,
            active,
            encryption,
            auth_bytes,
            retry_bytes,
            version_text: version.to_string(),
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct S2kCacheKey {
    version: i32,
    out_len: u8,
    s2k_type: u8,
    hash_alg: u8,
    coded_count: u8,
    salt: [u8; 8],
}

struct S2kCache {
    entries: HashMap<S2kCacheKey, Zeroizing<[u8; 32]>>,
    order: VecDeque<S2kCacheKey>,
    cap: usize,
}

impl S2kCache {
    fn new(cap: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            cap,
        }
    }

    fn get(&self, key: &S2kCacheKey) -> Option<Zeroizing<[u8; 32]>> {
        self.entries.get(key).map(|v| {
            let mut out = Zeroizing::new([0u8; 32]);
            out.copy_from_slice(&v[..]);
            out
        })
    }

    fn insert(&mut self, key: S2kCacheKey, value: Zeroizing<[u8; 32]>) {
        if self.cap == 0 || self.entries.contains_key(&key) {
            return;
        }
        while self.entries.len() >= self.cap {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            self.entries.remove(&oldest);
        }
        self.order.push_back(key);
        self.entries.insert(key, value);
    }
}

struct KeyBundle {
    keys: Vec<Key>,
    s2k: Mutex<S2kCache>,
}

impl KeyBundle {
    fn new(keys: Vec<Key>) -> Self {
        Self {
            keys,
            s2k: Mutex::new(S2kCache::new(S2K_CACHE_CAPACITY)),
        }
    }
}

pub(super) struct KeyCache {
    // Store keys and their bounded derived-S2K cache behind Arc so cache hits
    // clone only the pointer and drop zeroizes all key material once the cache
    // and all in-flight scopes release it.
    cache: Cache<(), Arc<KeyBundle>>,
}
impl KeyCache {
    pub(super) fn new() -> Self {
        Self::with_ttl(KEY_CACHE_TTL)
    }
    fn with_ttl(ttl: Duration) -> Self {
        Self {
            cache: Cache::builder().max_capacity(1).time_to_live(ttl).build(),
        }
    }
    pub(super) async fn clear(&self) {
        self.cache.invalidate(&()).await;
        self.cache.run_pending_tasks().await;
    }
    async fn load_with<F, Fut>(&self, fetch: F) -> Result<Arc<KeyBundle>>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<Vec<Key>>>,
    {
        self.cache
            .try_get_with((), async move {
                fetch().await.map(KeyBundle::new).map(Arc::new)
            })
            .await
            .map_err(|err| *err)
    }
}
struct Scope {
    pool: Option<PgPool>,
    cache: Option<Arc<KeyCache>>,
    keys: OnceCell<Arc<KeyBundle>>,
}
tokio::task_local! {static SCOPE: Scope;}
pub(super) async fn scoped<T>(repo: &InvoiceRepository, f: impl Future<Output = T>) -> T {
    SCOPE
        .scope(
            Scope {
                pool: repo.chat_keys.clone(),
                cache: repo.chat_key_cache.clone(),
                keys: OnceCell::new(),
            },
            f,
        )
        .await
}
impl InvoiceRepository {
    pub async fn with_chat_keys(mut self, options: PgConnectOptions) -> Result<Self> {
        let pool = PgPoolOptions::new()
            .max_connections(4)
            .min_connections(0)
            .acquire_timeout(Duration::from_secs(2))
            .idle_timeout(Some(Duration::from_secs(60)))
            .max_lifetime(Some(Duration::from_secs(900)))
            .test_before_acquire(false)
            .after_connect(|db, _| Box::pin(login_dao::configure(db)))
            .connect_with(options)
            .await?;
        self.chat_keys = Some(pool);
        self.chat_key_cache = Some(Arc::new(KeyCache::new()));
        Ok(self)
    }
}
async fn fetch_keys(pool: &PgPool) -> Result<Vec<Key>> {
    let rows = wire_read_dao::load_keys(pool).await?;
    if rows.is_empty() || rows.len() > 256 {
        return Err(UNAVAILABLE);
    }
    let mut keys = Vec::with_capacity(rows.len());
    for r in rows {
        let encryption = Zeroizing::new(r.try_get::<String, _>("encryption")?);
        let authentication = Zeroizing::new(r.try_get::<String, _>("authentication")?);
        let retry = Zeroizing::new(r.try_get::<String, _>("retry")?);
        keys.push(Key::new(
            r.try_get("version")?,
            r.try_get("active")?,
            encryption,
            &authentication,
            &retry,
        )?);
    }
    if keys.iter().filter(|k| k.active).count() != 1 {
        return Err(UNAVAILABLE);
    }
    Ok(keys)
}
async fn keys() -> Result<Arc<KeyBundle>> {
    if let Some(keys) = SCOPE
        .try_with(|s| s.keys.get().cloned())
        .map_err(|_| UNAVAILABLE)?
    {
        return Ok(keys);
    }
    let (pool, cache) = SCOPE
        .try_with(|s| (s.pool.clone(), s.cache.clone()))
        .map_err(|_| UNAVAILABLE)?;
    let pool = pool.ok_or(UNAVAILABLE)?;
    let keys = match cache {
        Some(cache) => cache.load_with(|| fetch_keys(&pool)).await?,
        None => Arc::new(KeyBundle::new(fetch_keys(&pool).await?)),
    };
    SCOPE
        .try_with(|s| s.keys.set(keys.clone()))
        .map_err(|_| UNAVAILABLE)?
        .map_err(|_| INVALID)?;
    Ok(keys)
}
pub(super) async fn fingerprint(
    _db: &mut PgConnection,
    actor: &str,
    digest: &str,
    version: Option<i32>,
) -> Result<String> {
    let bundle = keys().await?;
    let k = bundle
        .keys
        .iter()
        .find(|k| version.map_or(k.active, |v| v == k.version))
        .ok_or(INVALID)?;
    envelope::receipt(k, actor, digest)
}
type Inputs = Vec<(String, String)>;
async fn transform(inputs: Inputs, seal: bool) -> Result<Vec<String>> {
    if inputs.is_empty() {
        return Ok(vec![]);
    }
    let bundle = keys().await?;
    tokio::task::spawn_blocking(move || {
        let active = bundle.keys.iter().find(|k| k.active).ok_or(INVALID)?;
        inputs
            .into_iter()
            .map(|(context, text)| {
                if seal {
                    envelope::encrypt(active, &context, &text)
                } else {
                    envelope::decrypt(&bundle.keys, &context, &text, Some(&bundle.s2k))
                }
            })
            .collect()
    })
    .await
    .map_err(|_| UNAVAILABLE)?
}
pub(super) async fn encrypt_many(_db: &mut PgConnection, inputs: Inputs) -> Result<Vec<String>> {
    transform(inputs, true).await
}
pub(super) async fn decrypt_many(_db: &mut PgConnection, inputs: Inputs) -> Result<Vec<String>> {
    decrypt_batch(inputs).await
}
// Decrypt with the request-local key scope while the reader connection is
// still streaming authorised rows. No user connection is needed for keys.
pub(super) async fn decrypt_batch(inputs: Inputs) -> Result<Vec<String>> {
    transform(inputs, false).await
}
pub(super) async fn encrypt(db: &mut PgConnection, context: &str, text: &str) -> Result<String> {
    encrypt_many(db, vec![(context.into(), text.into())])
        .await?
        .pop()
        .ok_or(INVALID)
}
pub(super) async fn decrypt(db: &mut PgConnection, context: &str, text: &str) -> Result<String> {
    decrypt_many(db, vec![(context.into(), text.into())])
        .await?
        .pop()
        .ok_or(INVALID)
}

struct SearchMeta {
    id: String,
    room: String,
    run: Option<String>,
    operational: bool,
}

async fn decrypt_search_batch(
    bundle: Arc<KeyBundle>,
    inputs: Inputs,
    query: Arc<str>,
) -> Result<Vec<(usize, String)>> {
    if inputs.is_empty() {
        return Ok(vec![]);
    }
    tokio::task::spawn_blocking(move || {
        let mut matches = Vec::new();
        for (index, (context, text)) in inputs.into_iter().enumerate() {
            let body = Zeroizing::new(envelope::decrypt(
                &bundle.keys,
                &context,
                &text,
                Some(&bundle.s2k),
            )?);
            if !Zeroizing::new(body.to_lowercase()).contains(&*query) {
                continue;
            }
            matches.push((index, body.chars().take(150).collect()));
        }
        Ok(matches)
    })
    .await
    .map_err(|_| UNAVAILABLE)?
}

async fn flush_search_buffer(
    bundle: &mut Option<Arc<KeyBundle>>,
    query: &Arc<str>,
    pending_meta: &mut Vec<SearchMeta>,
    pending_inputs: &mut Inputs,
    buffered_bytes: &mut usize,
    matched: &mut (impl FnMut(String, String, Option<String>) + Send),
) -> Result<()> {
    *buffered_bytes = 0;
    if pending_inputs.is_empty() {
        return Ok(());
    }
    let key_bundle = match bundle {
        Some(existing) => Arc::clone(existing),
        None => {
            let loaded = keys().await?;
            Arc::clone(bundle.insert(loaded))
        }
    };
    let mut meta_iter = std::mem::take(pending_meta).into_iter();
    let mut input_iter = std::mem::take(pending_inputs).into_iter();
    loop {
        let mut batch_meta: Vec<SearchMeta> = meta_iter.by_ref().take(SEARCH_BATCH_SIZE).collect();
        let batch_inputs: Inputs = input_iter.by_ref().take(SEARCH_BATCH_SIZE).collect();
        if batch_meta.is_empty() {
            break;
        }
        if batch_meta.len() != batch_inputs.len() {
            return Err(INVALID);
        }
        let matched_rows =
            decrypt_search_batch(Arc::clone(&key_bundle), batch_inputs, Arc::clone(query)).await?;
        for (index, preview) in matched_rows {
            let meta = batch_meta.get_mut(index).ok_or(INVALID)?;
            let url = if meta.operational {
                Some(format!("/chats?room={}", meta.room))
            } else {
                meta.run
                    .take()
                    .map(|id| format!("/courses/{id}/workspace#course-chat"))
            };
            let id = std::mem::take(&mut meta.id);
            matched(id, preview, url);
        }
    }
    Ok(())
}

pub(super) async fn search_messages(
    db: &mut PgConnection,
    query: &str,
    limit: i64,
    mut matched: impl FnMut(String, String, Option<String>) + Send,
) -> Result<()> {
    // Single scan with LIMIT (limit + 1) replaces the separate OFFSET probe.
    // Buffer normal-sized result sets up to SEARCH_BUFFER_MAX_BYTES so oversized
    // searches fail before loading keys or running OpenPGP work.
    let cap = usize::try_from(limit).map_err(|_| INVALID)?;
    let fetch_limit = u64::try_from(limit.checked_add(1).ok_or(INVALID)?).map_err(|_| INVALID)?;
    let query = Arc::<str>::from(query);
    let mut key_bundle = None;
    let mut pending_meta = Vec::new();
    let mut pending_inputs = Vec::new();
    let mut buffered_bytes = 0usize;
    let mut seen = 0usize;

    {
        let mut stream = wire_read_dao::messages(db, fetch_limit);
        while let Some(row) = std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await {
            let row = row?;
            if seen == cap {
                return Err(ReadError::TooLarge);
            }
            seen += 1;
            let id: String = row.try_get("id")?;
            let room: String = row.try_get("room_id")?;
            let context = format!("message:{id}:{room}:body");
            let cipher: String = row.try_get("body")?;
            let run: Option<String> = row.try_get("course_run_id")?;
            let operational: bool = row.try_get("operational")?;
            buffered_bytes = buffered_bytes
                .saturating_add(context.len())
                .saturating_add(cipher.len());
            pending_inputs.push((context, cipher));
            pending_meta.push(SearchMeta {
                id,
                room,
                run,
                operational,
            });
            if buffered_bytes >= SEARCH_BUFFER_MAX_BYTES {
                flush_search_buffer(
                    &mut key_bundle,
                    &query,
                    &mut pending_meta,
                    &mut pending_inputs,
                    &mut buffered_bytes,
                    &mut matched,
                )
                .await?;
            }
        }
    }

    flush_search_buffer(
        &mut key_bundle,
        &query,
        &mut pending_meta,
        &mut pending_inputs,
        &mut buffered_bytes,
        &mut matched,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_key(version: i32) -> Key {
        Key::new(
            version,
            true,
            Zeroizing::new("a".repeat(64)),
            &"b".repeat(64),
            &"c".repeat(64),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn key_cache_reuses_keys_within_ttl_and_reloads_after_expiry_or_clear() {
        let ttl = Duration::from_millis(200);
        let cache = KeyCache::with_ttl(ttl);
        let first = cache
            .load_with(|| async { Ok(vec![sample_key(1)]) })
            .await
            .unwrap();
        assert_eq!(first.keys[0].version, 1);

        let hit = cache
            .load_with(|| async { panic!("cache should serve fresh keys without refetching") })
            .await
            .unwrap();
        assert!(Arc::ptr_eq(&first, &hit));

        tokio::time::sleep(ttl + Duration::from_millis(50)).await;
        let reloaded = cache
            .load_with(|| async { Ok(vec![sample_key(2)]) })
            .await
            .unwrap();
        assert_eq!(reloaded.keys[0].version, 2);
        assert!(!Arc::ptr_eq(&first, &reloaded));

        cache.clear().await;
        let after_clear = cache
            .load_with(|| async { Ok(vec![sample_key(3)]) })
            .await
            .unwrap();
        assert_eq!(after_clear.keys[0].version, 3);
        assert!(!Arc::ptr_eq(&reloaded, &after_clear));
    }

    #[tokio::test]
    async fn key_cache_coalesces_concurrent_loads_and_does_not_cache_errors() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::sync::Notify;

        let cache = Arc::new(KeyCache::new());
        let err = cache.load_with(|| async { Err(UNAVAILABLE) }).await.err();
        assert_eq!(err, Some(UNAVAILABLE));

        let loads = Arc::new(AtomicUsize::new(0));
        let started = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());

        let c1 = Arc::clone(&cache);
        let l1 = Arc::clone(&loads);
        let s1 = Arc::clone(&started);
        let r1 = Arc::clone(&release);
        let first = tokio::spawn(async move {
            c1.load_with(|| async move {
                l1.fetch_add(1, Ordering::SeqCst);
                s1.notify_one();
                r1.notified().await;
                Ok(vec![sample_key(4)])
            })
            .await
        });

        started.notified().await;

        let c2 = Arc::clone(&cache);
        let l2 = Arc::clone(&loads);
        let second = tokio::spawn(async move {
            c2.load_with(|| async move {
                l2.fetch_add(1, Ordering::SeqCst);
                Ok(vec![sample_key(5)])
            })
            .await
        });

        tokio::task::yield_now().await;
        release.notify_one();

        let first_keys = first.await.unwrap().unwrap();
        let second_keys = second.await.unwrap().unwrap();
        assert_eq!(loads.load(Ordering::SeqCst), 1);
        assert_eq!(first_keys.keys[0].version, 4);
        assert!(Arc::ptr_eq(&first_keys, &second_keys));
    }
}
