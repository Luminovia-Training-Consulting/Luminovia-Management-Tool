use std::{
    env,
    net::{IpAddr, SocketAddr},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};

const MAX_RESPONSE: usize = 4096;
const CHUNK: usize = 64 * 1024;

fn endpoint() -> Result<SocketAddr, ()> {
    let raw = env::var("LUMINOVIA_UPLOAD_CLAMAV_ADDR").map_err(|_| ())?;
    let addr: SocketAddr = raw.parse().map_err(|_| ())?;
    let ip = addr.ip();
    let private = ip.is_loopback()
        || match ip {
            IpAddr::V4(v) => v.is_private() || v.is_link_local(),
            IpAddr::V6(v) => v.is_unique_local() || v.is_unicast_link_local(),
        };
    if addr.port() != 3310 || !private {
        return Err(());
    }
    Ok(addr)
}

async fn write_all(s: &mut TcpStream, b: &[u8]) -> Result<(), ()> {
    s.write_all(b).await.map_err(|_| ())
}
async fn reply(s: &mut TcpStream) -> Result<String, ()> {
    let mut buf = Vec::with_capacity(128);
    while buf.len() < MAX_RESPONSE {
        let mut b = [0u8; 1];
        if s.read_exact(&mut b).await.is_err() {
            return Err(());
        }
        if b[0] == 0 {
            return String::from_utf8(buf).map_err(|_| ());
        }
        if b[0] < 0x20 || b[0] == 0x7f {
            return Err(());
        }
        buf.push(b[0]);
    }
    Err(())
}

pub(super) async fn scan(bytes: &[u8]) -> Result<(bool, String), ()> {
    if bytes.is_empty() || bytes.len() > luminovia_backend::upload_policy::MAX_FILE_SIZE {
        return Err(());
    }
    let addr = endpoint()?;
    timeout(Duration::from_secs(30), async {
        let mut s = TcpStream::connect(addr).await.map_err(|_| ())?;
        write_all(&mut s, b"zVERSION\0").await?;
        let v = reply(&mut s).await?;
        if v.len() > 512
            || luminovia_backend::invoice_repository::file_worker::scanner_receipt(
                &serde_json::to_vec(&serde_json::json!({"version":v})).map_err(|_| ())?,
            ) != true
        {
            return Err(());
        }
        drop(s);
        let mut s = TcpStream::connect(addr).await.map_err(|_| ())?;
        write_all(&mut s, b"zINSTREAM\0").await?;
        for chunk in bytes.chunks(CHUNK) {
            write_all(&mut s, &(chunk.len() as u32).to_be_bytes()).await?;
            write_all(&mut s, chunk).await?;
        }
        write_all(&mut s, &0u32.to_be_bytes()).await?;
        let r = reply(&mut s).await?;
        if r == "stream: OK" {
            Ok((true, v))
        } else if r.starts_with("stream: ") && r.ends_with(" FOUND") {
            Ok((false, v))
        } else {
            Err(())
        }
    })
    .await
    .map_err(|_| ())?
}
