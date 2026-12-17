//! Prepare and compare pg_dumpall globals while excluding only the reviewed
//! restore operator's generated declarations.
use std::io;

const MAX_GLOBALS: usize = 8 * 1024 * 1024;

fn invalid() -> io::Error {
    io::Error::other("Invalid globals inventory")
}

fn valid_operator(operator: &str) -> bool {
    let mut bytes = operator.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_lowercase() || b == b'_')
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// Remove the one synthetic role declaration that would conflict with the
/// isolated recovery operator. All other globals remain byte-for-byte intact.
pub(super) fn prepare(globals: &str) -> io::Result<Vec<u8>> {
    if globals.is_empty() || globals.len() >= MAX_GLOBALS || globals.contains('\0') {
        return Err(invalid());
    }
    let mut result = String::with_capacity(globals.len());
    let mut removed = false;
    for line in globals.split_inclusive('\n') {
        let content = line.strip_suffix('\n').unwrap_or(line);
        let content = content.strip_suffix('\r').unwrap_or(content);
        if !removed && content == "CREATE ROLE supabase_admin;" {
            removed = true;
            if line.ends_with('\n') {
                result.push('\n');
            }
        } else {
            result.push_str(line);
        }
    }
    if result.trim().is_empty() {
        return Err(invalid());
    }
    Ok(result.into_bytes())
}

fn normalized<'a>(text: &'a str, operator: Option<&str>) -> Vec<&'a str> {
    let operator = operator.map(|role| {
        (
            format!("CREATE ROLE {role};"),
            format!("ALTER ROLE {role} "),
        )
    });
    let mut lines = text
        .split('\n')
        .map(str::trim)
        .filter(|line| {
            !line.is_empty()
                && !line.starts_with("--")
                && !line.starts_with('\\')
                && operator.as_ref().is_none_or(|(create, alter)| {
                    *line != create.as_str() && !line.starts_with(alter.as_str())
                })
        })
        .collect::<Vec<_>>();
    lines.sort_unstable();
    lines
}

/// Compare globals with the legacy whitespace/comment normalization while
/// retaining every other role attribute, password hash and membership line.
pub(super) fn compare(expected: &str, actual: &str, operator: &str) -> io::Result<()> {
    if expected.is_empty()
        || actual.is_empty()
        || expected.len() >= MAX_GLOBALS
        || actual.len() >= MAX_GLOBALS
        || expected.contains('\0')
        || actual.contains('\0')
        || !valid_operator(operator)
    {
        return Err(invalid());
    }
    let expected = normalized(expected, None);
    let actual = normalized(actual, Some(operator));
    if expected.is_empty() || actual.is_empty() || expected != actual {
        return Err(invalid());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepare_removes_only_the_exact_bootstrap_role_line() {
        let globals = "-- captured\r\nCREATE ROLE supabase_admin;\r\nALTER ROLE app LOGIN PASSWORD 'hash';\r\n";
        let prepared = String::from_utf8(prepare(globals).unwrap()).unwrap();
        assert_eq!(
            prepared,
            "-- captured\r\n\nALTER ROLE app LOGIN PASSWORD 'hash';\r\n"
        );
        assert_eq!(
            prepare("CREATE ROLE supabase_admin;\nCREATE ROLE supabase_admin;\n").unwrap(),
            b"\nCREATE ROLE supabase_admin;\n"
        );
    }

    #[test]
    fn compare_ignores_only_operator_noise_and_preserves_passwords_and_memberships() {
        let expected = "-- dump\nCREATE ROLE postgres;\nALTER ROLE postgres PASSWORD 'SCRAM-A';\nGRANT reader TO postgres WITH ADMIN OPTION;\n";
        let actual = "CREATE ROLE postgres;\nGRANT reader TO postgres WITH ADMIN OPTION;\n\\connect postgres\nALTER ROLE restore_user SUPERUSER;\nALTER ROLE postgres PASSWORD 'SCRAM-A';\nCREATE ROLE restore_user;\n";
        assert!(compare(expected, actual, "restore_user").is_ok());
        assert!(
            compare(
                expected,
                &actual.replace("CREATE ROLE postgres;", ""),
                "restore_user"
            )
            .is_err()
        );
        assert!(
            compare(
                expected,
                &actual.replace("SCRAM-A", "SCRAM-B"),
                "restore_user"
            )
            .is_err()
        );
        assert!(
            compare(
                expected,
                &actual.replace("WITH ADMIN OPTION", ""),
                "restore_user"
            )
            .is_err()
        );
    }

    #[test]
    fn rejects_empty_or_invalid_inputs_without_echoing_content() {
        assert!(prepare("").is_err());
        assert!(compare("", "secret hash", "restore_user").is_err());
        let error = compare("password-bearing", "different", "bad role;--").unwrap_err();
        assert!(!error.to_string().contains("password-bearing"));
    }
}
