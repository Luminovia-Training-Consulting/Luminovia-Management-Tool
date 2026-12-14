//! Shared platform ordering only. Each command still decides which permissions
//! are required and whether equal-ranked peers can be managed.
pub(super) const ROLES: [&str; 7] = [
    "admin",
    "client",
    "guest",
    "lecturer",
    "management",
    "participant",
    "senior_lecturer",
];

pub(super) fn rank(role: &str) -> u8 {
    match role {
        "admin" => 3,
        "management" => 2,
        r if ROLES.contains(&r) => 1,
        _ => 0,
    }
}
