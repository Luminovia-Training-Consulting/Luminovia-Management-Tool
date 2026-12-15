use crate::{History, MAX_FILES, MAX_SQL, invalid};
use std::io::{self, Cursor, Read, Write};
use zip::{DateTime, ZipArchive, ZipWriter, write::SimpleFileOptions};

const MAX_ZIP: usize = MAX_SQL + (4 << 20);

impl History {
    /// Build a deterministic portable ZIP of the exact validated migration files.
    pub fn portable_zip(&self) -> io::Result<Vec<u8>> {
        if self.sources.is_empty() || self.sources.len() > MAX_FILES || self.size > MAX_SQL {
            return Err(invalid());
        }
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .last_modified_time(
                DateTime::from_date_and_time(2000, 1, 1, 0, 0, 0).map_err(|_| invalid())?,
            );
        for (name, bytes) in &self.sources {
            let entry = format!("supabase/migrations/{name}");
            writer.start_file(entry, options).map_err(|_| invalid())?;
            writer.write_all(bytes)?;
        }
        let bytes = writer.finish().map_err(|_| invalid())?.into_inner();
        if bytes.len() > MAX_ZIP {
            return Err(invalid());
        }
        let mut archive = ZipArchive::new(Cursor::new(bytes.as_slice())).map_err(|_| invalid())?;
        if archive.len() != self.sources.len() {
            return Err(invalid());
        }
        let mut total = 0usize;
        for (index, (name, expected)) in self.sources.iter().enumerate() {
            let entry_name = format!("supabase/migrations/{name}");
            let file = archive.by_index(index).map_err(|_| invalid())?;
            if file.name().map_err(|_| invalid())? != entry_name
                || file.size() as usize != expected.len()
            {
                return Err(invalid());
            }
            total = total
                .checked_add(expected.len())
                .filter(|n| *n <= MAX_SQL)
                .ok_or_else(invalid)?;
            let mut actual = Vec::with_capacity(expected.len());
            file.take(expected.len() as u64 + 1)
                .read_to_end(&mut actual)?;
            if actual != *expected {
                return Err(invalid());
            }
        }
        if total != self.size {
            return Err(invalid());
        }
        Ok(bytes)
    }
}
