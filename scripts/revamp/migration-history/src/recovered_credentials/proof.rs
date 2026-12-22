//! Verify a captured password against PostgreSQL's SCRAM-SHA-256 verifier.
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use hmac::{Hmac, KeyInit, Mac};
use pbkdf2::pbkdf2_hmac;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

const PREFIX: &str = "SCRAM-SHA-256$";
const MIN_ITERATIONS: u64 = 4096;
const MAX_ITERATIONS: u64 = 1_000_000;

fn base64_field(value: &str) -> Option<Zeroizing<Vec<u8>>> {
    if value.is_empty()
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'='))
    {
        return None;
    }
    STANDARD
        .decode(value)
        .or_else(|_| STANDARD_NO_PAD.decode(value))
        .ok()
        .map(Zeroizing::new)
}

fn hmac(key: &[u8], message: &[u8]) -> Option<Zeroizing<[u8; 32]>> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).ok()?;
    mac.update(message);
    let bytes: [u8; 32] = mac.finalize().into_bytes().into();
    Some(Zeroizing::new(bytes))
}

pub(super) fn verifies_scram(password: &str, encoded: &str) -> bool {
    let Some(rest) = encoded.strip_prefix(PREFIX) else {
        return false;
    };
    let Some((parameters, keys)) = rest.split_once('$') else {
        return false;
    };
    if keys.contains('$') {
        return false;
    }
    let Some((iterations, salt)) = parameters.split_once(':') else {
        return false;
    };
    let Some((stored_key, server_key)) = keys.split_once(':') else {
        return false;
    };
    if iterations.is_empty()
        || !iterations.bytes().all(|byte| byte.is_ascii_digit())
        || salt.contains(':')
        || stored_key.contains(':')
        || server_key.contains(':')
    {
        return false;
    }
    let Ok(iterations) = iterations.parse::<u64>() else {
        return false;
    };
    if !(MIN_ITERATIONS..=MAX_ITERATIONS).contains(&iterations) {
        return false;
    }
    let Some(salt) = base64_field(salt) else {
        return false;
    };
    let Some(expected_stored) = base64_field(stored_key) else {
        return false;
    };
    let Some(expected_server) = base64_field(server_key) else {
        return false;
    };
    if expected_stored.len() != 32 || expected_server.len() != 32 {
        return false;
    }

    let mut salted_password = Zeroizing::new([0u8; 32]);
    pbkdf2_hmac::<Sha256>(
        password.as_bytes(),
        &salt,
        iterations as u32,
        &mut *salted_password,
    );
    let Some(client_key) = hmac(&salted_password[..], b"Client Key") else {
        return false;
    };
    let stored_key: Zeroizing<[u8; 32]> = Zeroizing::new(Sha256::digest(&client_key[..]).into());
    let Some(server_key) = hmac(&salted_password[..], b"Server Key") else {
        return false;
    };
    let stored_matches = bool::from(stored_key[..].ct_eq(expected_stored.as_slice()));
    let server_matches = bool::from(server_key[..].ct_eq(expected_server.as_slice()));
    stored_matches & server_matches
}

#[cfg(test)]
pub(super) mod tests {
    use super::verifies_scram;

    // Fixed fixture values derived only from a synthetic password and salt.
    pub(in crate::recovered_credentials) const FIXTURE: &str = "SCRAM-SHA-256$4096:Zml4dHVyZS1zYWx0$tCPPleoEbAP1CVNSRJN8X/hGWa2Fx/Ubh6wN9y0G9ds=:MSpL2JuYrWa40lNFw/ARl8zk33jLa+o3umcVRTt6Uno=";

    #[test]
    fn synthetic_scram_password_matches_both_derived_keys() {
        assert!(verifies_scram("synthetic-only", FIXTURE));
        assert!(!verifies_scram("different-synthetic-password", FIXTURE));
        assert!(!verifies_scram(
            "synthetic-only",
            &FIXTURE.replace("tCPPleo", "uCPPleo")
        ));
        assert!(!verifies_scram(
            "synthetic-only",
            &FIXTURE.replace("MSpL2Ju", "NSpL2Ju")
        ));
    }

    #[test]
    fn parser_rejects_bad_shapes_base64_and_out_of_bound_iterations() {
        for malformed in [
            "",
            "SCRAM-SHA-1$4096:Zml4dHVyZS1zYWx0$stored:server",
            "SCRAM-SHA-256$4095:Zml4dHVyZS1zYWx0$tCPPleoEbAP1CVNSRJN8X/hGWa2Fx/Ubh6wN9y0G9ds=:MSpL2JuYrWa40lNFw/ARl8zk33jLa+o3umcVRTt6Uno=",
            "SCRAM-SHA-256$1000001:Zml4dHVyZS1zYWx0$tCPPleoEbAP1CVNSRJN8X/hGWa2Fx/Ubh6wN9y0G9ds=:MSpL2JuYrWa40lNFw/ARl8zk33jLa+o3umcVRTt6Uno=",
            "SCRAM-SHA-256$4096x:Zml4dHVyZS1zYWx0$tCPPleoEbAP1CVNSRJN8X/hGWa2Fx/Ubh6wN9y0G9ds=:MSpL2JuYrWa40lNFw/ARl8zk33jLa+o3umcVRTt6Uno=",
            "SCRAM-SHA-256$4096:%%%$tCPPleoEbAP1CVNSRJN8X/hGWa2Fx/Ubh6wN9y0G9ds=:MSpL2JuYrWa40lNFw/ARl8zk33jLa+o3umcVRTt6Uno=",
            "SCRAM-SHA-256$4096:Zml4dHVyZS1zYWx0$tCPPleoEbAP1CVNSRJN8X/hGWa2Fx/Ubh6wN9y0G9ds=:MSpL2JuYrWa40lNFw/ARl8zk33jLa+o3umcVRTt6Uno=$extra",
        ] {
            assert!(!verifies_scram("synthetic-only", malformed));
        }
    }
}
