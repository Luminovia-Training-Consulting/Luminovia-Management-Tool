use std::io::{Cursor, Write};
use zip::{CompressionMethod, DateTime, ZipWriter, write::SimpleFileOptions};

pub(super) fn write(files: &[(&str, &[u8])]) -> Option<Vec<u8>> {
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default()
        .system(zip::System::Unix)
        .compression_method(CompressionMethod::Stored)
        .last_modified_time(DateTime::from_date_and_time(2000, 1, 1, 0, 0, 0).ok()?)
        .unix_permissions(0o100644);
    for (path, bytes) in files {
        archive
            .start_file(format!("browser/{path}"), options)
            .ok()?;
        archive.write_all(bytes).ok()?;
    }
    Some(archive.finish().ok()?.into_inner())
}
