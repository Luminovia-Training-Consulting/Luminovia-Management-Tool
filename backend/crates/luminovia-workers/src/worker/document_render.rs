use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;

impl super::document_http::Service {
    pub(super) async fn render(
        &self,
        kind: &str,
        facts: &Value,
        brand: Option<Value>,
        locale: Option<&str>,
    ) -> Result<Vec<u8>, u16> {
        if self.worker.family() != "files" {
            return Err(503);
        }
        let payload = render_facts(kind, facts, brand, locale)?;
        let permit = tokio::time::timeout(
            std::time::Duration::from_secs(15),
            super::dispatch::PDF_SLOTS.acquire(),
        )
        .await
        .map_err(|_| 503u16)?
        .map_err(|_| 503u16)?;
        tokio::task::spawn_blocking(move || {
            use luminovia_db::invoice_repository::file_worker::{PdfError, render_pdf_value};
            let _permit = permit;
            render_pdf_value(&payload).map_err(|error| match error {
                PdfError::UnsupportedGlyph => 422u16,
                PdfError::Unavailable => 503u16,
            })
        })
        .await
        .map_err(|_| 503u16)?
    }
}

fn render_facts(
    kind: &str,
    facts: &Value,
    brand: Option<Value>,
    locale: Option<&str>,
) -> Result<Value, u16> {
    let lines = facts
        .get("render_lines")
        .and_then(Value::as_array)
        .filter(|lines| !lines.is_empty() && lines.iter().all(Value::is_string))
        .ok_or(503u16)?;
    let mut payload = json!({"kind":kind,"render_lines":lines});

    let passport = if kind == "qualification_passport" {
        Some(facts.get("data").and_then(Value::as_object).ok_or(503u16)?)
    } else {
        None
    };
    if let Some(data) = passport {
        let locale = data.get("locale").and_then(Value::as_str).ok_or(503u16)?;
        if !matches!(locale, "en" | "de") {
            return Err(503);
        }
        payload["locale"] = json!(locale);
    } else if let Some(value @ ("de" | "en")) = locale {
        payload["locale"] = json!(value);
    }
    if let Some(brand) = brand {
        payload["academy_pdf_brand"] = brand;
    }

    let issued = if let Some(data) = passport {
        facts
            .get("issued_at")
            .filter(|value| !value.is_null())
            .or_else(|| data.get("issued_at"))
    } else {
        facts.get("issued_at")
    };
    if let Some(issued) = issued {
        if !issued.is_string() {
            return Err(503);
        }
        payload["issued_at"] = issued.clone();
    }
    Ok(payload)
}

pub(super) fn academy_pdf_brand(kind: &str, facts: &Value) -> Result<Option<Value>, u16> {
    if !matches!(kind, "attendance" | "completion") {
        return Ok(None);
    }
    let Some(value) = facts.get("academy_pdf_brand") else {
        return Ok(None);
    };
    let brand = value.as_object().ok_or(503u16)?;
    if brand.len() != 3
        || brand
            .keys()
            .any(|key| !matches!(key.as_str(), "name" | "short_name" | "theme_color"))
    {
        return Err(503);
    }
    let name = safe_text(brand.get("name").and_then(Value::as_str).ok_or(503u16)?, 72)?;
    let short_name = safe_text(
        brand
            .get("short_name")
            .and_then(Value::as_str)
            .ok_or(503u16)?,
        20,
    )?;
    let color = brand
        .get("theme_color")
        .and_then(Value::as_str)
        .filter(|color| {
            color.len() == 7
                && color.starts_with('#')
                && color[1..]
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        })
        .ok_or(503u16)?;
    Ok(Some(json!({
        "name": name,
        "short_name": short_name,
        "theme_color": color,
    })))
}

fn safe_text(value: &str, limit: usize) -> Result<String, u16> {
    let is_js_trim_char = |ch: char| ch.is_whitespace() || ch == '\u{feff}';
    if value.is_empty()
        || value.chars().count() > limit
        || value.chars().next().is_some_and(is_js_trim_char)
        || value.chars().next_back().is_some_and(is_js_trim_char)
        || value
            .chars()
            .any(|ch| ch.is_control() || is_format(ch) || matches!(ch, '<' | '>'))
    {
        return Err(503);
    }
    Ok(value.nfc().collect())
}

fn is_format(ch: char) -> bool {
    matches!(ch as u32,
        0x00ad | 0x0600..=0x0605 | 0x061c | 0x06dd | 0x070f | 0x0890..=0x0891 |
        0x08e2 | 0x180e | 0x200b..=0x200f | 0x202a..=0x202e | 0x2060..=0x2064 |
        0x2066..=0x206f | 0xfeff | 0xfff9..=0xfffb | 0x110bd | 0x110cd |
        0x13430..=0x1343f | 0x1bca0..=0x1bca3 | 0x1d173..=0x1d17a | 0xe0001 |
        0xe0020..=0xe007f)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn legacy_brand_rules_match_typescript_normalization_and_validation() {
        let facts = json!({"academy_pdf_brand": {
            "name": "Cafe\u{301}", "short_name": "Academy", "theme_color": "#2b8574"
        }});
        let brand = academy_pdf_brand("attendance", &facts).unwrap().unwrap();
        assert_eq!(brand["name"], "Café");
        assert_eq!(brand["theme_color"], "#2b8574");
        for name in [" leading", "trailing ", "<b>", "a\u{200b}b", ""] {
            let facts = json!({"academy_pdf_brand": {"name": name, "short_name": "A", "theme_color": "#abcdef"}});
            assert_eq!(academy_pdf_brand("attendance", &facts), Err(503));
        }
        let bad_color = json!({"academy_pdf_brand": {"name": "A", "short_name": "A", "theme_color": "#ABCDEF"}});
        assert_eq!(academy_pdf_brand("completion", &bad_color), Err(503));
    }

    #[test]
    fn legacy_render_facts_require_string_lines_and_supported_passport_locale() {
        let valid =
            json!({"render_lines":["one"], "data":{"locale":"de"}, "issued_at":"2024-01-01"});
        let rendered = render_facts("qualification_passport", &valid, None, None).unwrap();
        assert_eq!(rendered["locale"], "de");
        assert_eq!(rendered["issued_at"], "2024-01-01");
        assert_eq!(
            render_facts("attendance", &json!({"render_lines": []}), None, None),
            Err(503)
        );
        assert_eq!(
            render_facts(
                "qualification_passport",
                &json!({"render_lines":["x"],"data":{"locale":"fr"}}),
                None,
                None
            ),
            Err(503)
        );
    }
}
