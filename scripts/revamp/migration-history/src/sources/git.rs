use super::{Result, Row};
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    thread,
};

const MAX_INPUT: usize = 16 * 1024 * 1024;
const MAX_OUTPUT: usize = 64 * 1024 * 1024;

pub(super) fn git(args: &[&str], input: &[u8]) -> Result<Vec<u8>> {
    if input.len() > MAX_INPUT || args.is_empty() {
        return Err("git input limit exceeded".into());
    }
    let mut child = Command::new("git")
        .env_clear()
        .env("PATH", std::env::var_os("PATH").ok_or("missing PATH")?)
        .args(args)
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_NO_LAZY_FETCH", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| format!("git {} failed", args[0]))?;
    let mut stdin = child.stdin.take().ok_or("git stdin unavailable")?;
    let mut stdout = child.stdout.take().ok_or("git stdout unavailable")?;
    let mut stderr = child.stderr.take().ok_or("git stderr unavailable")?;
    let bytes = input.to_vec();
    let writer = thread::spawn(move || -> std::io::Result<()> { stdin.write_all(&bytes) });
    let reader = thread::spawn(move || read_bounded(&mut stdout, MAX_OUTPUT));
    let errors = thread::spawn(move || read_bounded(&mut stderr, MAX_OUTPUT));
    let status = child
        .wait()
        .map_err(|_| format!("git {} failed", args[0]))?;
    writer
        .join()
        .map_err(|_| "git stdin failed")?
        .map_err(|_| "git stdin failed")?;
    let output = reader
        .join()
        .map_err(|_| "git output failed")?
        .map_err(|_| "git output limit exceeded")?;
    let _stderr = errors
        .join()
        .map_err(|_| "git error output failed")?
        .map_err(|_| "git error output limit exceeded")?;
    if !status.success() {
        return Err(format!("git {} failed", args[0]));
    }
    Ok(output)
}

fn read_bounded(reader: &mut impl Read, limit: usize) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::new();
    reader.take(limit as u64 + 1).read_to_end(&mut out)?;
    if out.len() > limit {
        return Err(std::io::Error::other("git output limit exceeded"));
    }
    Ok(out)
}

pub(super) fn verify_loose(rows: &[Row]) -> Result<()> {
    let mut input = Vec::new();
    for row in rows {
        if row.blob.len() < 40
            || row.blob.len() > 64
            || !row
                .blob
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            || row.sha.len() != 64
            || !row
                .sha
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err("invalid loose migration identity".into());
        }
        input.extend_from_slice(row.blob.as_bytes());
        input.push(b'\n');
    }
    let raw = git(&["cat-file", "--batch"], &input)?;
    let mut at = 0usize;
    for row in rows {
        let end = raw[at..]
            .iter()
            .position(|b| *b == b'\n')
            .map(|n| at + n)
            .ok_or("truncated git batch")?;
        let header = std::str::from_utf8(&raw[at..end]).map_err(|_| "invalid git batch header")?;
        let mut fields = header.split(' ');
        let (Some(oid), Some(kind), Some(length), None) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            return Err("invalid git batch header".into());
        };
        let size = length
            .parse::<usize>()
            .map_err(|_| "invalid git batch size")?;
        at = end.checked_add(1).ok_or("invalid git batch offset")?;
        let stop = at.checked_add(size).ok_or("invalid git batch size")?;
        if oid != row.blob || kind != "blob" || stop >= raw.len() || raw[stop] != b'\n' {
            return Err("invalid git batch object".into());
        }
        if crate::sha256(&raw[at..stop]) != row.sha {
            return Err(format!("source digest mismatch: {}", row.path));
        }
        at = stop + 1;
    }
    if at != raw.len() {
        return Err("trailing git batch output".into());
    }
    Ok(())
}
