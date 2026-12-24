//! Case policy for existing search cursors and shared import lock identities.
//! PostgreSQL's C locale folds ASCII only. UTF-8 libc locales use one scalar
//! per character, unlike Unicode full lowercasing (e.g. dotted I, final sigma).
mod dao;
use super::ReadError;
use sqlx::PgConnection;
use std::sync::OnceLock;

static DB_LOCALE: OnceLock<String> = OnceLock::new();

#[derive(Clone, Copy)]
pub(super) enum Case {
    Ascii,
    Simple,
    Full,
    Turkic,
}

impl Case {
    fn classify(provider: &str, locale: &str) -> Self {
        if provider != "i" && matches!(locale, "C" | "POSIX") {
            return Self::Ascii;
        }
        let language = locale
            .split(['_', '-', '.', '@'])
            .next()
            .unwrap_or_default();
        if matches!(language, "tr" | "az") {
            Self::Turkic
        } else if provider == "i" || locale == "PG_UNICODE_FAST" {
            Self::Full
        } else {
            Self::Simple
        }
    }

    // ASCII is locale-independent except for upper-case I in Turkic locales.
    // Only use this fast path for the supplied terms, never for stored rows.
    pub(super) async fn for_terms(
        db: &mut PgConnection,
        terms: &[&str],
    ) -> Result<Self, ReadError> {
        if terms.iter().all(|s| s.is_ascii() && !s.contains('I')) {
            Ok(Self::Ascii)
        } else {
            Self::load(db).await
        }
    }

    pub(super) async fn term(db: &mut PgConnection, text: &str) -> Result<String, ReadError> {
        Ok(Self::for_terms(db, &[text]).await?.lower(text))
    }

    pub(super) async fn load(db: &mut PgConnection) -> Result<Self, ReadError> {
        let cached = if let Some(value) = DB_LOCALE.get() {
            value.as_str()
        } else {
            let (provider, ctype, locale, icu) = dao::locale(db).await?;
            let locale = locale.or(icu).unwrap_or(ctype);
            let encoded = format!("{provider}\0{locale}");
            DB_LOCALE.get_or_init(|| encoded).as_str()
        };
        let (provider, locale) = cached.split_once('\0').unwrap_or(("", cached));
        Ok(Self::classify(provider, locale))
    }

    pub(super) fn lower(self, raw: &str) -> String {
        match self {
            Self::Ascii => raw.to_ascii_lowercase(),
            Self::Full => raw.to_lowercase(),
            _ if raw.is_ascii() && !matches!(self, Self::Turkic) => raw.to_ascii_lowercase(),
            _ => raw
                .chars()
                .map(|c| match c {
                    'I' if matches!(self, Self::Turkic) => 'ı',
                    _ => c.to_lowercase().next().unwrap_or(c),
                })
                .collect(),
        }
    }
}

/// Sort complete, bounded directories by display name. Unlike search cursors,
/// these lists are never paginated by PostgreSQL. Fold each label exactly once.
pub(super) fn named(
    rows: Vec<sqlx::postgres::PgRow>,
) -> Result<Vec<sqlx::postgres::PgRow>, ReadError> {
    use sqlx::Row;
    if rows.len() < 2 {
        return Ok(rows);
    }
    let mut keyed = rows
        .into_iter()
        .map(|row| {
            let name = row.try_get::<&str, _>("name")?.to_lowercase();
            let id = super::parse_uuid_bytes(row.try_get("id")?).map_err(|_| ReadError::Invalid)?;
            Ok(((name, id), row))
        })
        .collect::<Result<Vec<_>, ReadError>>()?;
    keyed.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    Ok(keyed.into_iter().map(|(_, row)| row).collect())
}
