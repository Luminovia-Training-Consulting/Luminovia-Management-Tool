use migration_history::{History, sha256, write_new};
use std::{env, ffi::OsStr, io, path::Path};

// Paths stay in their native representation. Only the archive digest is text.
fn archive_pin(value: &OsStr) -> io::Result<&str> {
    value
        .to_str()
        .filter(|s| s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "expected lowercase SHA-256"))
}

fn main() -> io::Result<()> {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    if args.first().is_some_and(|cmd| cmd == "check-sources") {
        let revision = match &args[1..] {
            [] => Some("HEAD"),
            [flag, rev] if flag == "--revision" => rev.to_str(),
            _ => None,
        };
        match revision
            .ok_or_else(|| "usage: check-sources [--revision <commit-ish>]".to_string())
            .and_then(migration_history::sources::check)
        {
            Ok(receipt) => println!("{receipt}"),
            Err(error) => {
                eprintln!("{}", serde_json::json!({"verified":false,"error":error}));
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    let (history, pin) = match args.as_slice() {
        [cmd, root, dest @ ..] if cmd == "checkout" && dest.len() <= 1 => {
            let history = History::from_checkout(Path::new(root))?;
            if let Some(path) = dest.first() {
                history.materialize(Path::new(path))?;
            }
            println!(
                "count={} fingerprint={} migration_inventory_sha256={}",
                history.count(),
                history.fingerprint(),
                history.migration_inventory_sha256()
            );
            return Ok(());
        }
        [cmd, src, dest] if cmd == "pack" => {
            let history = History::from_directory(Path::new(src))?;
            let bytes = history.pack()?;
            write_new(Path::new(dest), &bytes)?;
            (history, sha256(&bytes))
        }
        [cmd, archive, pin, rest @ ..] if cmd == "verify" && rest.len() <= 1 => {
            let pin = archive_pin(pin)?;
            let history = History::resolve(Path::new(archive), pin, rest.first().map(Path::new))?;
            (history, pin.to_owned())
        }
        [cmd, archive, pin, dest, rest @ ..] if cmd == "materialize" && rest.len() <= 1 => {
            let pin = archive_pin(pin)?;
            let history = History::resolve(Path::new(archive), pin, rest.first().map(Path::new))?;
            history.materialize(Path::new(dest))?;
            (history, pin.to_owned())
        }
        _ => {
            return Err(io::Error::other(
                "usage: checkout ROOT [NEW_DIRECTORY] | pack SOURCE ARCHIVE | verify ARCHIVE SHA256 [FORWARD] | materialize ARCHIVE SHA256 NEW_DIRECTORY [FORWARD]",
            ));
        }
    };
    println!(
        "archive_sha256={pin} count={} fingerprint={}",
        history.count(),
        history.fingerprint()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_pin_requires_a_canonical_digest() {
        let valid = "09abcdef".repeat(8);
        assert_eq!(archive_pin(OsStr::new(&valid)).unwrap(), valid);
        for bad in ["a".repeat(63), "A".repeat(64), "z".repeat(64)] {
            assert!(archive_pin(OsStr::new(&bad)).is_err());
        }
    }

    #[cfg(windows)]
    #[test]
    fn non_unicode_pin_returns_an_error() {
        use std::{ffi::OsString, os::windows::ffi::OsStringExt};
        assert!(archive_pin(&OsString::from_wide(&[0xd800])).is_err());
    }
}
