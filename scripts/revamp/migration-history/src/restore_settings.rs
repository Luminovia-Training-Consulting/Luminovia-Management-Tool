//! Shared value encoding and strict handling of nullable snapshot fields.
use sea_query::{Expr, Func};
use serde::{Deserialize, Deserializer};
use std::{fmt::Write as _, io};

pub(crate) fn nullable<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    input: D,
) -> Result<Option<T>, D::Error> {
    Option::deserialize(input)
}

pub(crate) fn identifier(input: &str) -> io::Result<String> {
    if input.is_empty() || input.len() > 63 || input.chars().any(char::is_control) {
        return Err(io::Error::other("invalid restore identifier"));
    }
    Ok(format!("\"{}\"", input.replace('"', "\"\"")))
}

// The query stream contains no data bytes verbatim. Hex avoids both SQL
// literal ambiguity and psql metacommand/variable interpretation.
pub(crate) fn data(input: &str) -> Expr {
    let mut hex = String::with_capacity(input.len() * 2);
    for byte in input.as_bytes() {
        write!(hex, "{byte:02x}").unwrap();
    }
    Func::cust("pg_catalog.convert_from")
        .arg(Func::cust("pg_catalog.decode").arg(hex).arg("hex"))
        .arg("UTF8")
        .into()
}
