pub(super) const SCHEMAS: [&str; 2] = ["public", "private"];
pub(super) const BOUNDARY: [&str; 4] = [
    "auth.audit_log_entries",
    "auth.users",
    "storage.buckets",
    "storage.objects",
];
pub(super) fn in_scope(schema: &str, name: &str, relkind: &str) -> bool {
    matches!(relkind, "r" | "p" | "v" | "m" | "f" | "S")
        && (SCHEMAS.contains(&schema)
            || BOUNDARY
                .iter()
                .any(|entry| entry.split_once('.') == Some((schema, name))))
}
