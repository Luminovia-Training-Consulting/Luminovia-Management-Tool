use reqwest::Response;
use sha2::{Digest, Sha256};

pub(super) async fn check(
    mut response: Response,
    probe: &super::paths::Probe,
) -> Result<(), &'static str> {
    let size = probe.size;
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
    probe.verify(
        response.status().as_u16(),
        total,
        &luminovia_backend::hex::encode_lower(&hash.finalize()),
        response.headers(),
    )
}
impl super::paths::Probe {
    pub(super) fn verify(
        &self,
        status: u16,
        total: u64,
        digest: &str,
        headers: &reqwest::header::HeaderMap,
    ) -> Result<(), &'static str> {
        if status != 200 || total != self.size || digest != self.digest {
            return Err("signed_bytes");
        }
        if self.uncached() && !super::headers::directive(headers, "no-store") {
            return Err("shell_cache");
        }
        Ok(())
    }
}
