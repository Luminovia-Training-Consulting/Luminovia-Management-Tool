//! A readable first line preserves the existing receipt, revision, moderation
//! and deletion lifecycle, even for clients that only understand plain text.
use super::{BAD, Result, Value, json};
const HEADERS: [&str; 5] = [
    "[★☆☆☆☆]\n",
    "[★★☆☆☆]\n",
    "[★★★☆☆]\n",
    "[★★★★☆]\n",
    "[★★★★★]\n",
];

pub(super) fn split(body: &str) -> (Option<u8>, &str) {
    for (i, prefix) in HEADERS.iter().enumerate() {
        if let Some(text) = body.strip_prefix(prefix) {
            return (Some(i as u8 + 1), text);
        }
    }
    (None, body)
}

pub(super) fn encode(text: Option<&str>, score: Option<u8>) -> Result<String> {
    let text = text.ok_or(BAD)?;
    // Zero explicitly clears an existing rating. Plain legacy posts stay unchanged.
    let prefix = match score.unwrap_or_default() {
        0 => "",
        s @ 1..=5 => HEADERS[s as usize - 1],
        _ => return Err(BAD),
    };
    if !text.trim().is_empty() && prefix.is_empty() && split(text).0.is_some() && score.is_some() {
        return Err(BAD);
    }
    if text.trim().is_empty() && prefix.is_empty() {
        return Err(BAD);
    }
    let stored = format!("{prefix}{text}");
    if stored.chars().count() > 5000 {
        return Err(BAD);
    }
    super::body(Some(&stored))?;
    Ok(stored)
}
pub(super) fn summary(rows: Vec<(String, String)>) -> Result<Value> {
    use std::collections::HashSet;
    if rows.len() > 50000 {
        return Err(BAD);
    }
    let mut seen = HashSet::new();
    let mut points = 0u32;
    for (author, header) in rows {
        if let (Some(stars), _) = split(&header)
            && seen.insert(author)
        {
            points += u32::from(stars);
        }
    }
    Ok(json!({"count":seen.len(),"points":points}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scores_round_trip_in_the_same_revision() {
        let original = "Zeit knapp, mehr Praxis nötig.";
        for stars in 1..=5 {
            let stored = encode(Some(original), Some(stars)).unwrap();
            assert_eq!(split(&stored), (Some(stars), original));
        }
        assert_eq!(
            split(&encode(Some(original), None).unwrap()),
            (None, original)
        );
        assert!(encode(Some(""), Some(4)).is_ok());
        assert!(encode(Some(" "), None).is_err());
        assert!(encode(Some(original), Some(6)).is_err());
        assert!(encode(Some(&"a".repeat(4993)), Some(1)).is_err());
        assert!(encode(Some(&"a".repeat(4992)), Some(1)).is_ok());
    }
    #[test]
    fn one_vote_per_author_and_newer_notes_do_not_erase_scores() {
        let data = vec![
            ("a", "note"),
            ("a", HEADERS[3]),
            ("b", HEADERS[1]),
            ("a", HEADERS[0]),
        ];
        let result = summary(
            data.into_iter()
                .map(|(a, h)| (a.to_owned(), h.to_owned()))
                .collect(),
        )
        .unwrap();
        assert_eq!(result, json!({"count":2,"points":6}));
        assert_eq!(summary(vec![]).unwrap(), json!({"count":0,"points":0}));
    }
}
