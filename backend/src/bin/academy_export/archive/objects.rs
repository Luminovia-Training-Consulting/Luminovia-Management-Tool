//! Verify each object's raw byte count and hash before requesting the next.
use super::super::{host::Source, invalid};
use super::{Retained, start};
use sha2::{Digest, Sha256};
use std::io::{self, Write};
use zip::{ZipWriter, write::StreamWriter};

pub(super) fn write(
    source: &impl Source,
    archive: &mut ZipWriter<StreamWriter<impl Write>>,
    files: Vec<Retained>,
) -> io::Result<()> {
    let mut buffer = vec![0_u8; 64 * 1024];
    for file in files {
        start(archive, &format!("files/{}", file.id))?;
        source.object(&file.object_path, |input| {
            let mut digest = Sha256::new();
            let mut remaining = file.size_bytes;
            while remaining > 0 {
                let count = remaining.min(buffer.len() as u64) as usize;
                let chunk = &mut buffer[..count];
                input.read_exact(chunk)?;
                digest.update(&*chunk);
                archive.write_all(chunk)?;
                remaining -= count as u64;
            }
            if input.read(&mut buffer[..1])? != 0
                || luminovia_backend::hex::encode_lower(&digest.finalize()) != file.sha256
            {
                return Err(invalid());
            }
            Ok(())
        })?;
    }
    Ok(())
}
