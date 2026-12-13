use migration_history::{History, sha256, write_new};
use std::{env, io, path::Path};

fn main() -> io::Result<()> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    let (history, pin) = match args.as_slice() {
        [cmd, src, dest] if cmd == "pack" => {
            let history = History::from_directory(Path::new(src))?;
            let bytes = history.pack()?;
            write_new(Path::new(dest), &bytes)?;
            (history, sha256(&bytes))
        }
        [cmd, archive, pin, rest @ ..] if cmd == "verify" && rest.len() <= 1 => (
            History::resolve(Path::new(archive), pin, rest.first().map(Path::new))?,
            pin.clone(),
        ),
        [cmd, archive, pin, dest, rest @ ..] if cmd == "materialize" && rest.len() <= 1 => {
            let history = History::resolve(Path::new(archive), pin, rest.first().map(Path::new))?;
            history.materialize(Path::new(dest))?;
            (history, pin.clone())
        }
        _ => {
            return Err(io::Error::other(
                "usage: pack SOURCE ARCHIVE | verify ARCHIVE SHA256 [FORWARD] | materialize ARCHIVE SHA256 NEW_DIRECTORY [FORWARD]",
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
