//! ZIP bytes go directly to the age encryptor.
//! The parent supplies Storage responses only after the database has exited.
mod manifest;
mod objects;
#[cfg(test)]
mod tests;

use super::host::Source;
use std::io::{self, Write};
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
    source: &impl Source,
    out: impl Write,
    id: &str,
    edition: &str,
    release: &str,
) -> io::Result<()> {
    let mut archive = ZipWriter::new_stream(out);
    // Source returns only after every database producer has exited successfully.
    let files =
        source.database(|reader| manifest::write(reader, id, edition, release, &mut archive))?;
    objects::write(source, &mut archive, files)?;
    archive.finish()?.flush()
}
