//! Validate the editor's restricted document tree and reproduce the plain-text
//! search index. Existing request identities hash PostgreSQL's JSONB encoding.
use super::super::training::receipts::fingerprint;
use super::{BAD, PgConnection, Result, Value};

pub(super) struct Document {
    pub(super) source: String,
    pub(super) text: String,
    pub(super) hash: String,
}

pub(in crate::invoice_repository) fn plain(value: &Value) -> Result<String> {
    let mut tree = Tree::default();
    tree.visit(value, 0)?;
    Ok(tree.text)
}
pub(super) async fn validate(db: &mut PgConnection, value: Value) -> Result<Document> {
    let text = plain(&value)?;
    if text.trim_matches(' ').is_empty() {
        return Err(BAD);
    }
    let wire = value.to_string();
    if wire.len() > 200_000 || wire.contains("\\u0000") && has_nul(&value) {
        return Err(BAD);
    }
    let source: String = sqlx::query_scalar("select $1::text::jsonb::text")
        .bind(wire)
        .fetch_one(db)
        .await?;
    if source.len() > 200_000 {
        return Err(BAD);
    }
    Ok(Document {
        hash: fingerprint(&source),
        source,
        text,
    })
}

fn has_nul(value: &Value) -> bool {
    match value {
        Value::String(s) => s.contains('\0'),
        Value::Object(o) => o.values().any(has_nul),
        Value::Array(a) => a.iter().any(has_nul),
        _ => false,
    }
}

fn keys(v: &Value, allowed: &[&str]) -> Result<()> {
    if !v
        .as_object()
        .ok_or(BAD)?
        .keys()
        .all(|k| allowed.contains(&k.as_str()))
    {
        return Err(BAD);
    }
    Ok(())
}

fn attrs(kind: &str, v: &Value) -> Result<()> {
    let Some(a) = v.get("attrs") else {
        return if kind == "heading" { Err(BAD) } else { Ok(()) };
    };
    match kind {
        "heading" => {
            keys(a, &["level"])?;
            if !matches!(a["level"].as_u64(), Some(1..=3)) {
                return Err(BAD);
            }
        }
        "orderedList" => {
            keys(a, &["start", "type"])?;
            if a.get("start").is_some() && !matches!(a["start"].as_u64(), Some(1..=1_000_000)) {
                return Err(BAD);
            }
            if !a["type"].is_null()
                && !matches!(a["type"].as_str(), Some("1" | "a" | "A" | "i" | "I"))
                && a["type"].as_u64() != Some(1)
            {
                return Err(BAD);
            }
        }
        "codeBlock" => {
            keys(a, &["language"])?;
            if !a["language"].is_null() {
                let s = a["language"].as_str().ok_or(BAD)?;
                if s.len() > 30
                    || !s
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'-'))
                {
                    return Err(BAD);
                }
            }
        }
        _ => keys(a, &[])?,
    }
    Ok(())
}

fn link(a: &Value) -> Result<()> {
    keys(a, &["href", "target", "rel", "class"])?;
    let href = a["href"].as_str().ok_or(BAD)?;
    let lower = href.to_ascii_lowercase();
    let allowed = lower.starts_with("https://")
        || lower.starts_with("http://")
        || lower.starts_with("mailto:")
        || (href.starts_with('/') && !href.starts_with("//"));
    if !allowed
        || href.chars().count() > 2000
        || href.trim_matches(' ') != href
        || href.contains('\\')
        || href.chars().any(char::is_control)
        || !a["class"].is_null()
        || (!a["target"].is_null() && !matches!(a["target"].as_str(), Some("_blank" | "_self")))
        || (!a["rel"].is_null()
            && !matches!(
                a["rel"].as_str(),
                Some("noopener noreferrer nofollow" | "noopener noreferrer")
            ))
    {
        return Err(BAD);
    }
    Ok(())
}

fn marks(kind: &str, v: &Value) -> Result<()> {
    let Some(marks) = v.get("marks") else {
        return Ok(());
    };
    let marks = marks.as_array().ok_or(BAD)?;
    if marks.len() > 6 || (kind != "text" && !marks.is_empty()) {
        return Err(BAD);
    }
    for mark in marks {
        keys(mark, &["type", "attrs"])?;
        match mark["type"].as_str().ok_or(BAD)? {
            "link" => link(&mark["attrs"])?,
            "bold" | "italic" | "underline" | "strike" | "code" => {
                if let Some(a) = mark.get("attrs") {
                    keys(a, &[])?
                }
            }
            _ => return Err(BAD),
        }
    }
    Ok(())
}

fn allowed(parent: &str, child: &str) -> bool {
    match parent {
        "doc" | "blockquote" | "listItem" => matches!(
            child,
            "paragraph"
                | "heading"
                | "bulletList"
                | "orderedList"
                | "blockquote"
                | "codeBlock"
                | "horizontalRule"
        ),
        "paragraph" | "heading" => matches!(child, "text" | "hardBreak"),
        "codeBlock" => child == "text",
        "bulletList" | "orderedList" => child == "listItem",
        _ => false,
    }
}

#[derive(Default)]
struct Tree {
    nodes: usize,
    chars: usize,
    text: String,
}
impl Tree {
    fn push(&mut self, s: &str) -> Result<()> {
        self.chars += s.chars().count();
        if self.chars > 40_000 {
            return Err(BAD);
        }
        self.text.push_str(s);
        Ok(())
    }
    fn visit(&mut self, v: &Value, depth: usize) -> Result<()> {
        self.nodes += 1;
        if depth > 16 || self.nodes > 1500 {
            return Err(BAD);
        }
        keys(v, &["type", "attrs", "marks", "content", "text"])?;
        let kind = v["type"].as_str().ok_or(BAD)?;
        if (depth == 0) != (kind == "doc") {
            return Err(BAD);
        }
        attrs(kind, v)?;
        marks(kind, v)?;
        if kind == "text" {
            if v.get("content").is_some() {
                return Err(BAD);
            }
            return self.push(v["text"].as_str().ok_or(BAD)?);
        }
        if v.get("text").is_some() {
            return Err(BAD);
        }
        if let Some(items) = v.get("content") {
            for (i, child) in items.as_array().ok_or(BAD)?.iter().enumerate() {
                let child_kind = child["type"].as_str().ok_or(BAD)?;
                if !allowed(kind, child_kind)
                    || (kind == "listItem" && i == 0 && child_kind != "paragraph")
                {
                    return Err(BAD);
                }
                self.visit(child, depth + 1)?;
                if matches!(
                    kind,
                    "doc" | "blockquote" | "listItem" | "bulletList" | "orderedList"
                ) {
                    self.push("\n")?
                }
            }
        }
        if matches!(kind, "hardBreak" | "horizontalRule") {
            self.push("\n")?
        }
        Ok(())
    }
}
