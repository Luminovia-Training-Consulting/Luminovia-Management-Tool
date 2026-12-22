//! Exactly one request per Unix stream. Server-generated challenges bind the
//! payload to this connection. The response is authenticated independently.
use super::dispatch::Worker;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use std::{
    fs,
    io::{self, Error, ErrorKind},
    path::Path,
    sync::Arc,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
};
use zeroize::Zeroizing;

const MAX_REQUEST: usize = 4 * 1024 * 1024;
const MAX_RESPONSE: usize = 8 * 1024 * 1024;
const AUTH: usize = 32;
pub struct Peer {
    key: Zeroizing<Vec<u8>>,
    worker: Arc<Worker>,
}
impl Peer {
    pub fn new(worker: Arc<Worker>, secret: &Path) -> io::Result<Self> {
        use std::os::unix::fs::PermissionsExt;
        let meta = fs::symlink_metadata(secret)?;
        if !secret.is_absolute()
            || !meta.is_file()
            || meta.permissions().mode() & 0o077 != 0
            || !(64..=65).contains(&meta.len())
        {
            return Err(ErrorKind::InvalidInput.into());
        }
        let mut key = Zeroizing::new(fs::read(secret)?);
        if key.last() == Some(&b'\n') {
            key.pop();
        }
        if key.len() != 64 || !key.iter().all(u8::is_ascii_hexdigit) {
            return Err(ErrorKind::InvalidInput.into());
        }
        Ok(Self { worker, key })
    }
    fn mac(&self, domain: u8, challenge: &[u8; 32], data: &[u8]) -> Hmac<Sha256> {
        let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(&self.key) else {
            panic!("HMAC-SHA256 accepts any key length");
        };
        mac.update(&[domain]);
        mac.update(self.worker.family().as_bytes());
        mac.update(challenge);
        mac.update(data);
        mac
    }
    pub async fn serve(self: Arc<Self>, mut io: UnixStream) -> io::Result<()> {
        let mut challenge = [0u8; 32];
        getrandom::fill(&mut challenge).map_err(|_| Error::other("challenge unavailable"))?;
        io.write_all(&challenge).await?;
        let size = io.read_u32().await? as usize;
        if !(4..=MAX_REQUEST).contains(&size) {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut supplied = [0; AUTH];
        io.read_exact(&mut supplied).await?;
        let mut bytes = Zeroizing::new(vec![0; size]);
        io.read_exact(&mut bytes).await?;
        self.mac(1, &challenge, &bytes)
            .verify_slice(&supplied)
            .map_err(|_| Error::from(ErrorKind::PermissionDenied))?;
        let (name, body) = bytes.split_at(
            bytes
                .iter()
                .position(|v| *v == 0)
                .ok_or(ErrorKind::InvalidInput)?,
        );
        if !(1..=80).contains(&name.len())
            || !name
                .iter()
                .all(|v| v.is_ascii_lowercase() || v.is_ascii_digit() || *v == b'_')
            || body.get(1) != Some(&b'{')
        {
            return Err(ErrorKind::InvalidInput.into());
        }
        let name = std::str::from_utf8(name).map_err(|_| ErrorKind::InvalidInput)?;
        let reply = match self.worker.call(name, &body[1..]).await {
            Ok(data) => serde_json::json!({"data":data,"error":null}),
            Err(code) => {
                serde_json::json!({"data":null,"error":{"code":code,"message":"Request declined"}})
            }
        };
        let payload =
            Zeroizing::new(serde_json::to_vec(&reply).map_err(|_| ErrorKind::InvalidData)?);
        if payload.len() > MAX_RESPONSE {
            return Err(ErrorKind::InvalidData.into());
        }
        io.write_u32(payload.len() as u32).await?;
        io.write_all(&self.mac(2, &challenge, &payload).finalize().into_bytes())
            .await?;
        io.write_all(&payload).await?;
        io.shutdown().await
    }
}
