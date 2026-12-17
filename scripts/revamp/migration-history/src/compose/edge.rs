use std::io;

const START: &str = "  # Portal Edge handlers use user JWTs for business permissions and separate server-only keys.\n  functions:\n";
const END: &str = "  # Private API-key/routing boundary forwards only approved application services.\n  api-gw:\n";
const CACHE: &str = "  deno-cache: null\n";

fn boundary_error() -> io::Error {
    io::Error::other("Unexpected Deno functions compose boundary")
}

pub(super) fn service_header(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("  ") else {
        return false;
    };
    let Some((name, _)) = rest.split_once(':') else {
        return false;
    };
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"_-".contains(&byte))
}

/// Remove only the reviewed Edge functions service and Deno cache volume.
/// Database healthcheck transformations are intentionally handled elsewhere.
pub(super) fn remove(source: &str) -> io::Result<String> {
    if source.match_indices(START).count() == 0
        && source.match_indices("\n  functions:\n").count() == 0
    {
        if source.lines().any(|line| {
            line.strip_prefix("  functions:")
                .is_some_and(|tail| tail.trim().is_empty())
        }) || source.contains("/home/deno/functions/")
            || source.contains("deno-cache")
            || source.contains("supabase/edge-runtime")
        {
            return Err(io::Error::other(
                "Deno functions references remain in native compose",
            ));
        }
        return Ok(source.to_owned());
    }
    let Some((first, _)) = source.match_indices(START).next() else {
        return Err(boundary_error());
    };
    if source.match_indices(START).count() != 1
        || source.match_indices("\n  functions:\n").count() != 1
    {
        return Err(boundary_error());
    }
    let body_start = first + START.len();
    let Some(relative_end) = source[body_start..].find(END) else {
        return Err(boundary_error());
    };
    let end = body_start + relative_end;
    if source.match_indices(END).count() != 1 || source[body_start..end].lines().any(service_header)
    {
        return Err(boundary_error());
    }
    let removed = &source[first..end];
    if !removed.contains("image: supabase/edge-runtime:")
        || !removed.contains("/home/deno/functions/main")
        || !removed.contains("- deno-cache:/root/.cache/deno\n")
    {
        return Err(boundary_error());
    }

    let mut result = String::with_capacity(source.len());
    result.push_str(&source[..first]);
    result.push_str(&source[end..]);
    if result.match_indices(CACHE).count() != 1 {
        return Err(io::Error::other("Unexpected Deno cache volume boundary"));
    }
    let cache = result.find(CACHE).ok_or_else(boundary_error)?;
    result.replace_range(cache..cache + CACHE.len(), "");
    if result.lines().any(|line| {
        line.strip_prefix("  functions:")
            .is_some_and(|tail| tail.trim().is_empty())
    }) || result.contains("/home/deno/functions/")
        || result.contains("deno-cache")
        || result.contains("supabase/edge-runtime")
    {
        return Err(io::Error::other(
            "Deno functions references remain in native compose",
        ));
    }
    Ok(result)
}
