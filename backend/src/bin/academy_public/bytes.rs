use reqwest::Response;
use sha2::{Digest, Sha256};

pub(super) async fn check(
    mut response: Response,
    size: u64,
    digest: &str,
    uncached: bool,
) -> Result<(), &'static str> {
    if response
        .content_length()
        .is_some_and(|length| length > size)
    {
        return Err("response_size");
    }
    let mut total = 0u64;
    let mut hash = Sha256::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "transport")? {
        total = total
            .checked_add(chunk.len() as u64)
            .ok_or("response_size")?;
        if total > size {
            return Err("response_size");
        }
        hash.update(&chunk);
    }
    if total != size || format!("{:x}", hash.finalize()) != digest {
        return Err("signed_bytes");
    }
    if uncached && !super::headers::directive(response.headers(), "no-store") {
        return Err("shell_cache");
    }
    Ok(())
}
