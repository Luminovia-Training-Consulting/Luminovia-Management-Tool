//! Present only fields selected by the authenticated document projections.
//! The PDF adapter embeds fonts and performs final Unicode normalization.
use serde_json::Value;

mod assignment;
mod attendance;
mod completion;
mod statement;

fn printable(value: &Value) -> String {
    match value {
        Value::String(s) => s
            .chars()
            .filter(|c| !matches!(*c,'\0'..='\x08'|'\x0b'|'\x0c'|'\x0e'..='\x1f'|'\x7f'))
            .collect(),
        Value::Number(n) => n.to_string(),
        Value::Bool(true) => "Ja / Yes".into(),
        Value::Bool(false) => "Nein / No".into(),
        _ => "-".into(),
    }
}

pub(crate) fn assignment(data: &Value, hash: &str, locale: Option<&str>) -> Vec<String> {
    assignment::lines(data, hash, locale)
}
pub(crate) fn statement(data: &Value, hash: &str) -> Vec<String> {
    statement::lines(data, hash)
}
pub(crate) fn course(facts: &Value, completion: bool) -> Option<Vec<String>> {
    if completion {
        Some(completion::lines(facts))
    } else {
        attendance::lines(facts)
    }
}
