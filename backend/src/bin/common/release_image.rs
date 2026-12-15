/// Accept a Docker image name with a sha256 digest, optionally preceded by a tag.
pub(crate) fn is_image(s: &str) -> bool {
    let Some((repo, digest)) = s.split_once("@sha256:") else {
        return false;
    };
    if digest.len() != 64
        || !digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || repo.is_empty()
        || !repo.is_ascii()
    {
        return false;
    }
    let (name, tag) = match repo.rsplit_once(':') {
        Some((name, tag)) => (name, Some(tag)),
        None => (repo, None),
    };
    let bytes = name.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    if bytes
        .iter()
        .any(|b| !(b.is_ascii_alphanumeric() || b"./_-".contains(b)))
    {
        return false;
    }
    tag.is_none_or(|tag| {
        !tag.is_empty()
            && tag
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    })
}
