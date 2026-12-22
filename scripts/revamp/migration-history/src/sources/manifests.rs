use super::{Result, Row};
use crate::valid_version;

pub(super) const MANIFESTS: [&str; 9] = [
    "scripts/revamp/migration-history/manifests/migration-sources.tsv",
    "scripts/revamp/migration-history/manifests/main-c83799ef-migration-additions.tsv",
    "scripts/revamp/migration-history/manifests/main-26ee25ff-migration-additions.tsv",
    "scripts/revamp/migration-history/manifests/main-d6a3422-migration-additions.tsv",
    "scripts/revamp/migration-history/manifests/main-9e8c8a2-migration-additions.tsv",
    "scripts/revamp/migration-history/manifests/main-a4580aa5-migration-additions.tsv",
    "scripts/revamp/migration-history/manifests/main-dc95c03c-migration-additions.tsv",
    "scripts/revamp/migration-history/manifests/main-d9d0bed6-migration-additions.tsv",
    "scripts/revamp/migration-history/manifests/main-20261222-migration-additions.tsv",
];
const HEADER: &str = "version\tpath\tgit_blob\tsha256";

pub(super) fn parse(bytes: &[u8], name: &str) -> Result<Vec<Row>> {
    let text = std::str::from_utf8(bytes).map_err(|_| format!("{name}: invalid UTF-8"))?;
    let normalized = text.replace("\r\n", "\n");
    let content = normalized.strip_suffix('\n').unwrap_or(&normalized);
    let mut lines = content.split('\n');
    if lines.next() != Some(HEADER) {
        return Err(format!("{name}: invalid header"));
    }
    let mut previous = String::new();
    let mut rows = Vec::new();
    for (index, line) in lines.enumerate() {
        let fields: Vec<_> = line.split('\t').collect();
        if fields.len() != 4 {
            return Err(format!("{name}:{}: invalid columns", index + 2));
        }
        let (version, path, blob, sha) = (fields[0], fields[1], fields[2], fields[3]);
        let migration_name = path.strip_prefix("supabase/migrations/").unwrap_or("");
        let filename_version = migration_name.get(..14).filter(|v| valid_version(v));
        let suffix = migration_name.get(14..).unwrap_or("");
        let stem = suffix
            .strip_prefix('_')
            .and_then(|s| s.strip_suffix(".sql"))
            .unwrap_or("");
        let valid_path = filename_version == Some(version)
            && !stem.is_empty()
            && stem
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
        if !valid_version(version)
            || !valid_path
            || version <= previous.as_str()
            || !(40..=64).contains(&blob.len())
            || !blob
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || sha.len() != 64
            || !sha
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(format!("{name}:{}: invalid or unordered row", index + 2));
        }
        previous = version.to_owned();
        rows.push(Row {
            version: version.to_owned(),
            path: path.to_owned(),
            blob: blob.to_owned(),
            sha: sha.to_owned(),
        });
    }
    Ok(rows)
}
