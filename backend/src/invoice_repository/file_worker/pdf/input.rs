use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

pub(super) struct Input {
    pub(super) title: String,
    pub(super) lines: Vec<String>,
    pub(super) brand: Option<String>,
    pub(super) short_name: Option<String>,
    pub(super) accent: [u8; 3],
    pub(super) issued_at: Option<String>,
}

pub(super) fn parse(body: &[u8]) -> Option<Input> {
    let value: Value = serde_json::from_slice(body).ok()?;
    parse_value(&value)
}

pub(super) fn parse_value(value: &Value) -> Option<Input> {
    let object = value.as_object()?;
    if object.keys().any(|key| {
        !matches!(
            key.as_str(),
            "kind" | "render_lines" | "locale" | "academy_pdf_brand" | "issued_at"
        )
    }) {
        return None;
    }
    let kind = value["kind"].as_str()?;
    let locale = value["locale"].as_str();
    if locale.is_some_and(|value| !matches!(value, "de" | "en")) {
        return None;
    }
    let title = match kind {
        "completion" => "Teilnahmebestätigung / Completion record",
        "attendance" => "Anwesenheitsbericht / Attendance report",
        "earnings_statement" => "Honorarübersicht / Earnings statement",
        "assignment_confirmation" => match locale.unwrap_or("default") {
            "de" => "Auftragsbestätigung",
            "en" => "Assignment confirmation",
            "default" => "Auftragsbestätigung / Assignment confirmation",
            _ => return None,
        },
        "qualification_passport" => match locale? {
            "en" => "Qualification passport",
            "de" => "Qualifikationspass",
            _ => return None,
        },
        _ => return None,
    }
    .to_owned();
    let raw_lines = value["render_lines"].as_array()?;
    if raw_lines.is_empty() || raw_lines.len() > 10_000 {
        return None;
    }
    let mut lines = Vec::with_capacity(raw_lines.len() + 1);
    for raw in raw_lines {
        let line = raw.as_str()?;
        if line.encode_utf16().count() > 20_000 {
            return None;
        }
        lines.push(
            line.chars()
                .filter(|c| !matches!(*c as u32, 0..=8 | 11..=12 | 14..=31 | 127))
                .collect::<String>()
                .nfc()
                .collect(),
        );
    }
    let (brand, short_name, accent) = match value.get("academy_pdf_brand") {
        None => (None, None, [23, 71, 181]),
        Some(brand_value) if matches!(kind, "attendance" | "completion") => {
            let brand_obj = brand_value.as_object()?;
            if brand_obj.len() != 3
                || brand_obj
                    .keys()
                    .any(|k| !matches!(k.as_str(), "name" | "short_name" | "theme_color"))
            {
                return None;
            }
            let name = safe_brand(brand_obj.get("name")?.as_str()?, 72)?;
            let short = safe_brand(brand_obj.get("short_name")?.as_str()?, 20)?;
            let color = brand_obj.get("theme_color")?.as_str()?;
            if color.len() != 7
                || !color.starts_with('#')
                || !color[1..]
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                return None;
            }
            let accent = [
                u8::from_str_radix(&color[1..3], 16).ok()?,
                u8::from_str_radix(&color[3..5], 16).ok()?,
                u8::from_str_radix(&color[5..7], 16).ok()?,
            ];
            lines.insert(0, format!("Herausgeber / Issuer: {name}"));
            (Some(name), Some(short), accent)
        }
        Some(_) => return None,
    };
    if lines.len() > 10_000
        || lines
            .iter()
            .any(|line| line.encode_utf16().count() > 20_000)
    {
        return None;
    }
    let issued_at = match value.get("issued_at") {
        None => None,
        Some(text) => Some(text.as_str()?.to_owned()),
    };
    Some(Input {
        title,
        lines,
        brand,
        short_name,
        accent,
        issued_at,
    })
}

fn safe_brand(value: &str, max: usize) -> Option<String> {
    if value.trim() != value
        || value.is_empty()
        || value.chars().count() > max
        || value.chars().any(|c| c.is_control() || matches!(c as u32, 0x7f..=0x9f | 0x200b..=0x200f | 0x202a..=0x202e | 0x2060..=0x206f) || matches!(c, '<' | '>'))
    {
        return None;
    }
    Some(value.nfc().collect())
}
