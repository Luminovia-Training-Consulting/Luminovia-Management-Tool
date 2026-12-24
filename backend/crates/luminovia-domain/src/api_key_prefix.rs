//! Keep the validation prefix NUL-terminated in native string tables. Adjacent
//! literals must never look like the payload of a Supabase server key.
pub const SECRET: &str = match c"sb_secret_".to_str() {
    Ok(prefix) => prefix,
    Err(_) => panic!("non-ASCII key prefix"),
};
