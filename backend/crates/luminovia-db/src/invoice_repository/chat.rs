//! Conversation bodies are only passed here after checking room and message
//! visibility. Keep key material out of user sessions and clear it per request.
use super::{InvoiceRepository, ReadError};

use moka::future::Cache;
use sqlx::{
    PgConnection, PgPool, Row,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::{sync::Arc, time::Duration};
use tokio::sync::OnceCell;
use zeroize::ZeroizeOnDrop;
mod envelope {
    //! Versioned envelope compatible with the existing text, S2K and SEIPDv1
    //! packets (both legacy rPGP 0.22.1 and PostgreSQL pgcrypto ciphertexts).
    //! Verify the outer context MAC before decoding any OpenPGP packets.
    use super::{INVALID, Key, Result};
    use aes::{Aes128, Aes192, Aes256};
    use cfb_mode::{Decryptor, Encryptor, cipher::KeyIvInit};
    use hmac::{Hmac, KeyInit, Mac};
    use luminovia_domain::hex::encode_lower;
    use sha1::Sha1;
    use sha2::{Digest, Sha256, Sha384, Sha512};
    use subtle::ConstantTimeEq;
    use zeroize::Zeroizing;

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

    const AES_BLOCK_LEN: usize = 16;
    const SEIPD_PREFIX_LEN: usize = AES_BLOCK_LEN + 2;
    const MDC_LEN: usize = 22;
    const MDC_HEADER: [u8; 2] = [0xD3, 0x14];

    fn decode(s: &str) -> Result<Vec<u8>> {
        luminovia_domain::hex::decode_lower(s)
            .filter(|b| !b.is_empty())
            .ok_or(INVALID)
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
        Ok(format!(
            "chat-hmac-v{}:{}",
            key.version,
            encode_lower(&bytes)
        ))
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

    fn read_packet(input: &mut &[u8]) -> Result<(u8, Vec<u8>)> {
        let b0 = take_u8(input)?;
        if (b0 & 0x80) == 0 {
            return Err(INVALID);
        }
        if (b0 & 0x40) != 0 {
            let packet_tag = b0 & 0x3F;
            let mut body = Vec::new();
            loop {
                let l0 = take_u8(input)?;
                match l0 {
                    0..=191 => {
                        body.extend_from_slice(take_bytes(input, usize::from(l0))?);
                        return Ok((packet_tag, body));
                    }
                    192..=223 => {
                        let l1 = take_u8(input)?;
                        let len = ((usize::from(l0) - 192) << 8) + usize::from(l1) + 192;
                        body.extend_from_slice(take_bytes(input, len)?);
                        return Ok((packet_tag, body));
                    }
                    255 => {
                        let bytes: [u8; 4] =
                            take_bytes(input, 4)?.try_into().map_err(|_| INVALID)?;
                        let len =
                            usize::try_from(u32::from_be_bytes(bytes)).map_err(|_| INVALID)?;
                        body.extend_from_slice(take_bytes(input, len)?);
                        return Ok((packet_tag, body));
                    }
                    224..=254 => {
                        let chunk_len = 1usize.checked_shl(u32::from(l0 & 0x1F)).ok_or(INVALID)?;
                        body.extend_from_slice(take_bytes(input, chunk_len)?);
                    }
                }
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
        Ok((packet_tag, take_bytes(input, len)?.to_vec()))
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

    fn hash_s2k_round<D: Digest>(
        round: usize,
        spec: S2k<'_>,
        passphrase: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>> {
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
                let data_size = salt.len() + passphrase.len();
                if data_size == 0 {
                    return Err(INVALID);
                }
                let decoded = (16usize + usize::from(coded_count & 15))
                    .checked_shl(u32::from(coded_count >> 4) + 6)
                    .ok_or(INVALID)?;
                let mut remaining = decoded.max(data_size);
                let reps = (1024 / data_size).max(1);
                let mut chunk = Zeroizing::new(Vec::with_capacity(reps * data_size));
                for _ in 0..reps {
                    chunk.extend_from_slice(salt);
                    chunk.extend_from_slice(passphrase);
                }
                while remaining >= chunk.len() {
                    hasher.update(&*chunk);
                    remaining -= chunk.len();
                }
                if remaining > 0 {
                    hasher.update(&chunk[..remaining]);
                }
            }
        }
        Ok(Zeroizing::new(hasher.finalize().to_vec()))
    }

    fn derive_s2k_key(
        spec: S2k<'_>,
        passphrase: &[u8],
        out_len: usize,
    ) -> Result<Zeroizing<Vec<u8>>> {
        let mut out = Zeroizing::new(Vec::with_capacity(out_len));
        let mut round = 0usize;
        while out.len() < out_len {
            let digest = match spec.hash_alg() {
                HASH_SHA1 => hash_s2k_round::<Sha1>(round, spec, passphrase)?,
                HASH_SHA256 => hash_s2k_round::<Sha256>(round, spec, passphrase)?,
                HASH_SHA384 => hash_s2k_round::<Sha384>(round, spec, passphrase)?,
                HASH_SHA512 => hash_s2k_round::<Sha512>(round, spec, passphrase)?,
                _ => return Err(INVALID),
            };
            let take = (out_len - out.len()).min(digest.len());
            out.extend_from_slice(&digest[..take]);
            round += 1;
        }
        Ok(out)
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
        cfb_encrypt(ALG_AES256, &kek, &mut *wrapped_session)?;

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
        let mut cursor = raw.as_slice();
        let (skesk_tag, skesk_body) = read_packet(&mut cursor)?;
        let (seipd_tag, seipd_body) = read_packet(&mut cursor)?;
        if skesk_tag != TAG_SKESK || seipd_tag != TAG_SEIPD || !cursor.is_empty() {
            return Err(INVALID);
        }

        let mut skesk = skesk_body.as_slice();
        if take_u8(&mut skesk)? != 4 {
            return Err(INVALID);
        }
        let sym_alg = take_u8(&mut skesk)?;
        let sym_key_len = key_len(sym_alg)?;
        let s2k = parse_s2k(&mut skesk)?;
        let kek = derive_s2k_key(s2k, key.encryption.as_bytes(), sym_key_len)?;

        let (session_alg, session_key) = if skesk.is_empty() {
            (sym_alg, kek)
        } else {
            let mut decrypted = Zeroizing::new(skesk.to_vec());
            cfb_decrypt(sym_alg, &kek, &mut decrypted)?;
            if decrypted.len() < 2 {
                return Err(INVALID);
            }
            let inner_alg = decrypted[0];
            if decrypted.len() != 1 + key_len(inner_alg)? {
                return Err(INVALID);
            }
            (inner_alg, Zeroizing::new(decrypted[1..].to_vec()))
        };

        if seipd_body.first() != Some(&1) || seipd_body.len() < 1 + SEIPD_PREFIX_LEN + MDC_LEN {
            return Err(INVALID);
        }
        let mut plain = Zeroizing::new(seipd_body[1..].to_vec());
        cfb_decrypt(session_alg, &session_key, &mut plain)?;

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
        let inner_body = Zeroizing::new(inner_body);
        if inner_tag != TAG_LITERAL || !inner.is_empty() {
            return Err(INVALID);
        }
        if inner_body.len() < 6 || !matches!(inner_body[0], b't' | b'u' | b'b') {
            return Err(INVALID);
        }
        let data_offset = 6 + usize::from(inner_body[1]);
        if inner_body.len() < data_offset {
            return Err(INVALID);
        }
        let payload = Zeroizing::new(
            std::str::from_utf8(&inner_body[data_offset..])
                .map_err(|_| INVALID)?
                .to_owned(),
        );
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
            Key {
                version,
                active: true,
                encryption: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                    .into(),
                authentication: "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210"
                    .into(),
                retry: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
            }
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
            cfb_encrypt(ALG_AES256, &kek, &mut wrapped).unwrap();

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
                let dec = decrypt(std::slice::from_ref(&key), CONTEXT, &enc).unwrap();
                assert_eq!(dec, text);
            }
        }

        #[test]
        fn decrypts_legacy_rpgp_and_pgcrypto_vectors() {
            let key = test_key(1);
            assert_eq!(
                decrypt(std::slice::from_ref(&key), CONTEXT, RPGP_0_22_1_VECTOR).unwrap(),
                SAMPLE_TEXT
            );
            assert_eq!(
                decrypt(std::slice::from_ref(&key), CONTEXT, PGCRYPTO_SHORT_VECTOR).unwrap(),
                SAMPLE_TEXT
            );
            assert_eq!(
                decrypt(std::slice::from_ref(&key), CONTEXT, PGCRYPTO_EMPTY_VECTOR).unwrap(),
                ""
            );
            assert_eq!(
                decrypt(std::slice::from_ref(&key), CONTEXT, PGCRYPTO_CRLF_VECTOR).unwrap(),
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
            assert_eq!(body, vec![0x10, 0x20]);
            assert!(cursor.is_empty());
        }

        #[test]
        fn rejects_tampered_and_malformed_envelopes() {
            let key = test_key(1);
            let enc = encrypt(&key, CONTEXT, SAMPLE_TEXT).unwrap();
            let parts: Vec<&str> = enc.split(':').collect();
            assert_eq!(parts.len(), 3);

            // Wrong key version.
            assert!(decrypt(&[test_key(2)], CONTEXT, &enc).is_err());
            // Wrong context.
            assert!(
                decrypt(
                    std::slice::from_ref(&key),
                    "message:other:room-1:body",
                    &enc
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
            assert!(decrypt(std::slice::from_ref(&key), CONTEXT, &bad_mac).is_err());

            // Tampered SEIPD byte with recomputed outer MAC must fail MDC check.
            let mut raw = decode(parts[1]).unwrap();
            *raw.last_mut().unwrap() ^= 0x01;
            let bad_mdc = sign_raw(&key, CONTEXT, &raw);
            assert!(decrypt(std::slice::from_ref(&key), CONTEXT, &bad_mdc).is_err());

            // Truncated packet with recomputed outer MAC.
            let raw_orig = decode(parts[1]).unwrap();
            let truncated = sign_raw(&key, CONTEXT, &raw_orig[..raw_orig.len() - 5]);
            assert!(decrypt(std::slice::from_ref(&key), CONTEXT, &truncated).is_err());

            // Trailing garbage after SEIPD packet with recomputed outer MAC.
            let mut trailing = raw_orig;
            trailing.push(0x00);
            let bad_trailing = sign_raw(&key, CONTEXT, &trailing);
            assert!(decrypt(std::slice::from_ref(&key), CONTEXT, &bad_trailing).is_err());

            // Non-SEIPD Tag 9 packet.
            let tag9 = [0xC9, 2, 0x01, 0x02];
            assert!(
                decrypt(
                    std::slice::from_ref(&key),
                    CONTEXT,
                    &sign_raw(&key, CONTEXT, &tag9)
                )
                .is_err()
            );

            // Non-literal inner packet (e.g. compressed Tag 8).
            let non_literal = encrypt_custom_inner(&key, CONTEXT, 8, &[0, 1, 2]);
            assert!(decrypt(std::slice::from_ref(&key), CONTEXT, &non_literal).is_err());

            // Invalid UTF-8 in inner literal data packet.
            let mut bad_utf8 = vec![b't', 0, 0, 0, 0, 0];
            bad_utf8.extend_from_slice(CONTEXT.as_bytes());
            bad_utf8.push(31);
            bad_utf8.extend_from_slice(&[0xFF, 0xFE]);
            let invalid_utf8 = encrypt_custom_inner(&key, CONTEXT, TAG_LITERAL, &bad_utf8);
            assert!(decrypt(std::slice::from_ref(&key), CONTEXT, &invalid_utf8).is_err());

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
#[derive(ZeroizeOnDrop)]
struct Key {
    version: i32,
    active: bool,
    encryption: String,
    authentication: String,
    retry: String,
}
pub(super) struct KeyCache {
    // Store keys behind Arc so cache hits clone only the pointer and Key::drop
    // zeroizes key material once the cache and all in-flight scopes release it.
    cache: Cache<(), Arc<Vec<Key>>>,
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
    async fn load_with<F, Fut>(&self, fetch: F) -> Result<Arc<Vec<Key>>>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<Vec<Key>>>,
    {
        self.cache
            .try_get_with((), async move { fetch().await.map(Arc::new) })
            .await
            .map_err(|err| *err)
    }
}
struct Scope {
    pool: Option<PgPool>,
    cache: Option<Arc<KeyCache>>,
    keys: OnceCell<Arc<Vec<Key>>>,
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
        let k = Key {
            version: r.try_get("version")?,
            active: r.try_get("active")?,
            encryption: r.try_get("encryption")?,
            authentication: r.try_get("authentication")?,
            retry: r.try_get("retry")?,
        };
        if k.version < 1
            || [&k.encryption, &k.authentication, &k.retry]
                .iter()
                .any(|key| {
                    key.len() != 64
                        || !key
                            .bytes()
                            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                })
        {
            return Err(INVALID);
        }
        keys.push(k);
    }
    if keys.iter().filter(|k| k.active).count() != 1 {
        return Err(UNAVAILABLE);
    }
    Ok(keys)
}
async fn keys() -> Result<Arc<Vec<Key>>> {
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
        None => Arc::new(fetch_keys(&pool).await?),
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
    let keys = keys().await?;
    let k = keys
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
    let keys = keys().await?;
    tokio::task::spawn_blocking(move || {
        let active = keys.iter().find(|k| k.active).ok_or(INVALID)?;
        inputs
            .into_iter()
            .map(|(context, text)| {
                if seal {
                    envelope::encrypt(active, &context, &text)
                } else {
                    envelope::decrypt(&keys, &context, &text)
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
pub(super) async fn search_messages(
    db: &mut PgConnection,
    query: &str,
    limit: i64,
    mut matched: impl FnMut(String, String, Option<String>) + Send,
) -> Result<()> {
    // Reject oversized searches before fetching bodies or doing any costly
    // OpenPGP work. Both reads use the same actor-bound transaction snapshot.
    let cap = usize::try_from(limit).map_err(|_| INVALID)?;
    if wire_read_dao::oversized(db, limit as u64).await? {
        return Err(ReadError::TooLarge);
    }

    let mut stream = wire_read_dao::messages(db, limit.checked_add(1).ok_or(INVALID)? as u64);
    let mut seen = 0;
    loop {
        let mut batch = Vec::with_capacity(100);
        let mut inputs = Vec::with_capacity(100);
        while batch.len() < 100 {
            let Some(row) = std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await else {
                break;
            };
            let row = row?;
            if seen == cap {
                return Err(ReadError::TooLarge);
            }
            seen += 1;
            let id: String = row.try_get("id")?;
            let room: String = row.try_get("room_id")?;
            inputs.push((format!("message:{id}:{room}:body"), row.try_get("body")?));
            batch.push((
                id,
                room,
                row.try_get::<Option<String>, _>("course_run_id")?,
                row.try_get::<bool, _>("operational")?,
            ));
        }
        let end = batch.len() < 100;
        let clear = decrypt_batch(inputs).await?;
        if batch.len() != clear.len() {
            return Err(INVALID);
        }
        for ((id, room, run, operational), body) in batch.into_iter().zip(clear) {
            let body = zeroize::Zeroizing::new(body);
            if !zeroize::Zeroizing::new(body.to_lowercase()).contains(query) {
                continue;
            }
            let url = if operational {
                Some(format!("/chats?room={room}"))
            } else {
                run.map(|id| format!("/courses/{id}/workspace#course-chat"))
            };
            matched(id, body.chars().take(150).collect(), url);
        }
        if end {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_key(version: i32) -> Key {
        Key {
            version,
            active: true,
            encryption: "a".repeat(64),
            authentication: "b".repeat(64),
            retry: "c".repeat(64),
        }
    }

    #[tokio::test]
    async fn key_cache_reuses_keys_within_ttl_and_reloads_after_expiry_or_clear() {
        let ttl = Duration::from_millis(200);
        let cache = KeyCache::with_ttl(ttl);
        let first = cache
            .load_with(|| async { Ok(vec![sample_key(1)]) })
            .await
            .unwrap();
        assert_eq!(first[0].version, 1);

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
        assert_eq!(reloaded[0].version, 2);
        assert!(!Arc::ptr_eq(&first, &reloaded));

        cache.clear().await;
        let after_clear = cache
            .load_with(|| async { Ok(vec![sample_key(3)]) })
            .await
            .unwrap();
        assert_eq!(after_clear[0].version, 3);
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
        assert_eq!(first_keys[0].version, 4);
        assert!(Arc::ptr_eq(&first_keys, &second_keys));
    }
}
