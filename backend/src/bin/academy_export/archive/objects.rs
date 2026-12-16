//! Read each length-framed storage response before requesting the next object.
//! Only the validated version ID is used as a ZIP path component.
use super::super::invalid;
use super::{Retained, start};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::{self, BufRead, Write};
use zip::{ZipWriter, write::StreamWriter};

#[derive(Serialize)]
struct Request<'a> {
    object_path: &'a str,
    size_bytes: u64,
}

pub(super) fn write(
    input: &mut impl BufRead,
    archive: &mut ZipWriter<StreamWriter<impl Write>>,
    requests: &mut impl Write,
    files: Vec<Retained>,
) -> io::Result<()> {
    let mut buffer = vec![0_u8; 64 * 1024];
    for file in files {
        start(archive, &format!("files/{}", file.id))?;
        serde_json::to_writer(
            &mut *requests,
            &Request {
                object_path: &file.object_path,
                size_bytes: file.size_bytes,
            },
        )?;
        requests.write_all(b"\n")?;
        requests.flush()?;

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

        // Binary data may itself contain a status marker. Consume exactly
        // four additional bytes without reading ahead into another response.
        let mut status = [0; 4];
        input.read_exact(&mut status)?;
        if status != *b"@ok\n" || format!("{:x}", digest.finalize()) != file.sha256 {
            return Err(invalid());
        }
    }
    Ok(())
}
