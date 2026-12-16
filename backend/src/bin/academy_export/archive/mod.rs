//! Private duplex protocol. ZIP bytes go directly to the age encryptor.
//! The parent supplies Storage responses only after the database has exited.
mod manifest;
mod objects;
#[cfg(test)]
mod tests;

use super::invalid;
use std::io::{self, BufRead, Write};
use zip::{
    CompressionMethod, ZipWriter,
    write::{SimpleFileOptions, StreamWriter},
};

struct Retained {
    object_path: String,
    id: String,
    size_bytes: u64,
    sha256: String,
}

fn start(archive: &mut ZipWriter<StreamWriter<impl Write>>, name: &str) -> io::Result<()> {
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .unix_permissions(0o600)
        .large_file(true);
    archive.start_file(name, options)?;
    Ok(())
}

pub(super) fn pack(
    mut input: impl BufRead,
    out: impl Write,
    mut requests: impl Write,
) -> io::Result<()> {
    let mut archive = ZipWriter::new_stream(out);
    let files = manifest::write(&mut input, &mut archive)?;
    objects::write(&mut input, &mut archive, &mut requests, files)?;
    archive.finish()?.flush()?;
    // The parent closes stdin on this marker. It must still check our exit
    // status and that of the encryptor before publishing any ciphertext.
    requests.write_all(b"@done\n")?;
    requests.flush()?;
    if !input.fill_buf()?.is_empty() {
        return Err(invalid());
    }
    Ok(())
}
