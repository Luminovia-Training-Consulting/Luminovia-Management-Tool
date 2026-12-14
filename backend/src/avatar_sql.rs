//! Exact version writer shared with the offline command installer.
pub(crate) const INSERT_VERSION: &str = "insert into private.reservation_write_version(id,document_id,version,object_path,original_name,mime_type,size_bytes,uploaded_by,client_id)
        values($1::text::uuid,$2::text::uuid,$3,$4,$5,$6,$7,auth.uid(),$8::text::uuid)";
