use krilla::metadata::{DateTime, Metadata};

/// Apply the same user-facing metadata as the TypeScript PDF renderer.
pub(super) fn set(
    doc: &mut krilla::Document,
    title: &str,
    brand: Option<&str>,
    issued_at: Option<&str>,
) -> Option<()> {
    let instant = match issued_at {
        Some(value) => {
            let normalized = value.replace(' ', "T");
            normalized.parse::<jiff::Timestamp>().ok()?
        }
        None => "2000-01-01T00:00:00Z".parse::<jiff::Timestamp>().ok()?,
    };
    let utc = time::OffsetDateTime::from_unix_timestamp(instant.as_second()).ok()?;
    let date = DateTime::new(utc.year().try_into().ok()?)
        .month(utc.month() as u8)
        .day(utc.day())
        .hour(utc.hour())
        .minute(utc.minute())
        .second(utc.second())
        .utc_offset_hour(0);
    let brand = brand.map(str::trim).filter(|value| !value.is_empty());
    let organization = brand
        .unwrap_or("Luminovia Training & Consulting")
        .to_owned();
    let creator = brand.unwrap_or("Luminovia Portal").to_owned();
    let metadata = Metadata::new()
        .title(title.to_owned())
        .authors(vec![organization])
        .creator(creator.clone())
        .producer(creator)
        .creation_date(date);
    doc.set_metadata(metadata);
    Some(())
}
