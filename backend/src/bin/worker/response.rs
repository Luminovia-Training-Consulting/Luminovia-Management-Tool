//! Single-pass response limits for Supabase Auth, private objects and API calls.
//! The caller decides whether an oversized reply is a conflict or an outage.
use zeroize::Zeroizing;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Error {
    TooLarge,
    Transport,
}

impl Error {
    pub(super) fn status(self, oversized: u16) -> u16 {
        match self {
            Self::TooLarge => oversized,
            Self::Transport => 503,
        }
    }
}

pub(super) async fn consume(
    mut response: reqwest::Response,
    limit: usize,
    mut receive: impl FnMut(&[u8]),
) -> Result<usize, Error> {
    if response
        .content_length()
        .is_some_and(|len| len > limit as u64)
    {
        return Err(Error::TooLarge);
    }
    let mut size = 0;
    while let Some(chunk) = response.chunk().await.map_err(|_| Error::Transport)? {
        if chunk.len() > limit - size {
            return Err(Error::TooLarge);
        }
        size += chunk.len();
        receive(&chunk);
    }
    Ok(size)
}

pub(super) async fn private_bytes(
    response: reqwest::Response,
    limit: usize,
) -> Result<Zeroizing<Vec<u8>>, Error> {
    // Don't reserve an untrusted, file-sized Content-Length. Wipe partial
    // authentication responses on errors as well as after decoding.
    let capacity = response
        .content_length()
        .unwrap_or(0)
        .min(limit.min(65536) as u64);
    let mut bytes = Zeroizing::new(Vec::with_capacity(capacity as usize));
    consume(response, limit, |chunk| bytes.extend_from_slice(chunk)).await?;
    Ok(bytes)
}
