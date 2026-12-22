//! Read the complete installed migration statements for the storage history check.
pub(super) fn render() -> String {
    // One extra row lets the consumer detect an oversized baseline.
    super::database_dao::probe_queries::history(785)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    #[test]
    fn history_read_matches_the_controllers_exact_grant() {
        let controller =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/bin/updater/config.rs");
        let text = std::fs::read_to_string(controller).unwrap();
        let digest = luminovia_backend::hex::encode_lower(&Sha256::digest(render()));
        let grant = format!("    \"{digest}\";");
        assert!(text.contains("pub(crate) const STORAGE_HISTORY_QUERY_SHA256: &str ="));
        assert_eq!(text.lines().filter(|line| *line == grant).count(), 1);
    }
}
