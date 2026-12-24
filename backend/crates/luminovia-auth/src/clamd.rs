//! Shared native uploader and release preflight protocol. Only local endpoints are supplied.
use std::{net::SocketAddr, time::Duration};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};

const MAX_RESPONSE: usize = 4096;
const CHUNK: usize = 64 * 1024;
pub const UPLOAD_ENDPOINT: &str = "127.0.0.1:3310";

async fn reply(s: &mut (impl AsyncRead + Unpin)) -> Result<String, ()> {
    let mut buffer = [0u8; MAX_RESPONSE];
    let mut used = 0;
    while used < buffer.len() {
        let count = s.read(&mut buffer[used..]).await.map_err(|_| ())?;
        if count == 0 {
            return Err(());
        }
        let block = &buffer[used..used + count];
        if let Some(end) = block.iter().position(|byte| byte.is_ascii_control()) {
            if block[end] != 0 || end + 1 != count {
                return Err(());
            }
            return std::str::from_utf8(&buffer[..used + end])
                .map(str::to_owned)
                .map_err(|_| ());
        }
        used += count;
    }
    Err(())
}

async fn send_file(s: &mut (impl AsyncWrite + Unpin), bytes: &[u8]) -> std::io::Result<()> {
    s.write_all(b"zINSTREAM\0").await?;
    for chunk in bytes.chunks(CHUNK) {
        s.write_all(&(chunk.len() as u32).to_be_bytes()).await?;
        s.write_all(chunk).await?;
    }
    s.write_all(&0u32.to_be_bytes()).await
}

fn verdict(line: &str) -> Result<bool, ()> {
    if line == "stream: OK" {
        return Ok(true);
    }
    match line
        .strip_prefix("stream: ")
        .and_then(|v| v.strip_suffix(" FOUND"))
    {
        Some(name) if !name.trim().is_empty() => Ok(false),
        _ => Err(()),
    }
}

async fn version(s: &mut (impl AsyncRead + AsyncWrite + Unpin)) -> Result<String, ()> {
    s.write_all(b"zVERSION\0").await.map_err(|_| ())?;
    let value = reply(s).await?;
    if value.len() > 512 || !luminovia_domain::scanner_version::scanner_version_valid(&value) {
        return Err(());
    }
    Ok(value)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanError;

pub async fn scan(addr: SocketAddr, bytes: &[u8]) -> Result<(bool, String), ScanError> {
    if bytes.is_empty() || bytes.len() > luminovia_domain::upload_policy::MAX_FILE_SIZE {
        return Err(ScanError);
    }
    timeout(Duration::from_secs(30), async {
        let mut s = TcpStream::connect(addr).await.map_err(|_| ScanError)?;
        let v = version(&mut s).await.map_err(|_| ScanError)?;
        drop(s);
        let mut s = TcpStream::connect(addr).await.map_err(|_| ScanError)?;
        send_file(&mut s, bytes).await.map_err(|_| ScanError)?;
        Ok((
            verdict(&reply(&mut s).await.map_err(|_| ScanError)?).map_err(|_| ScanError)?,
            v,
        ))
    })
    .await
    .map_err(|_| ScanError)?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn disabled_version_and_stale_signatures_fail_closed() {
        let fresh = format!(
            "ClamAV 1.4.3/12345/{}",
            jiff::Timestamp::now().strftime("%a %b %e %T %Y")
        );
        for value in [
            "COMMAND UNAVAILABLE",
            "ClamAV 1.4.3/12345/Thu Jan  1 00:00:00 1970",
            fresh.as_str(),
        ] {
            let (mut client, mut server) = tokio::io::duplex(128);
            let (result, ()) = tokio::join!(version(&mut client), async {
                let mut command = [0; 9];
                server.read_exact(&mut command).await.unwrap();
                assert_eq!(&command, b"zVERSION\0");
                server.write_all(value.as_bytes()).await.unwrap();
                server.write_all(&[0]).await.unwrap();
            });
            assert_eq!(result.is_ok(), value == fresh);
        }
    }
    #[tokio::test]
    async fn bounded_reply_accepts_split_frames_and_rejects_malformed_data() {
        let (mut client, mut peer) = tokio::io::duplex(3);
        let (line, written) = tokio::join!(reply(&mut client), peer.write_all(b"stream: OK\0"));
        written.unwrap();
        assert_eq!(line.as_deref(), Ok("stream: OK"));
        for mut input in [
            b"stream: OK".as_slice(),
            b"stream: OK\n\0",
            b"stream: OK\0extra",
            b"stream: \xff\0",
            &[b'x'; MAX_RESPONSE],
        ] {
            assert!(reply(&mut input).await.is_err());
        }
        assert_eq!(verdict("stream: OK"), Ok(true));
        assert_eq!(verdict("stream: Fixture FOUND"), Ok(false));
        assert_eq!(verdict("stream:  FOUND"), Err(()));
        assert_eq!(
            verdict("stream: INSTREAM size limit exceeded. ERROR"),
            Err(())
        );
    }

    #[tokio::test]
    async fn stream_frames_preserve_bytes_across_chunk_boundary() {
        let mut bytes = vec![42; CHUNK];
        bytes.extend_from_slice(b"end");
        let mut wire = Vec::new();
        send_file(&mut wire, &bytes).await.unwrap();
        let data = wire.strip_prefix(b"zINSTREAM\0").unwrap();
        assert_eq!(&data[..4], &(CHUNK as u32).to_be_bytes());
        assert_eq!(&data[4..4 + CHUNK], &bytes[..CHUNK]);
        assert_eq!(&data[4 + CHUNK..], b"\0\0\0\x03end\0\0\0\0");
    }
}
