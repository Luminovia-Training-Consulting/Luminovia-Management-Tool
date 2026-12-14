use serde_json::Value;

use super::printable;

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}

fn items<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(value) => value.as_f64().is_some_and(|number| number != 0.0),
        Value::String(value) => !value.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

pub(super) fn lines(data: &Value, hash: &str) -> Vec<String> {
    let mut result = vec![
        format!(
            "Konto / Account: {}",
            printable(field(data, "account_name"))
        ),
        format!(
            "Zeitraum / Period: {} - {} (Ende exklusiv / end exclusive)",
            printable(field(data, "from")),
            printable(field(data, "until")),
        ),
        format!("Umfang / Scope: {}", printable(field(data, "scope"))),
    ];
    for item in items(data, "claims") {
        result.push(String::new());
        result.push(format!(
            "Kurs / Course: {}",
            printable(field(item, "title"))
        ));
        result.push(format!(
            "Auftraggeber / Customer: {}",
            printable(field(item, "customer_name"))
        ));
        result.push(format!(
            "Dozierende Person / Lecturer: {}",
            printable(field(item, "lecturer_name"))
        ));
        result.push(format!(
            "Übernommen / Accepted: {} | {}",
            printable(field(item, "accepted_at")),
            printable(field(item, "status")),
        ));
        result.push(format!(
            "Honorar / Accepted rate: {} {} | {}",
            printable(field(item, "amount")),
            printable(field(item, "currency")),
            printable(field(item, "rate_unit")),
        ));
        result.push(format!(
            "Gesamthonorar / Accepted total: {} {}",
            printable(field(item, "total_amount")),
            printable(field(item, "currency")),
        ));
        if item.get("terms_version").is_some() {
            result.push(format!(
                "Konditionenfassung / Terms version: {}",
                printable(field(item, "terms_version")),
            ));
        }
        let sessions = match item.get("sessions").and_then(Value::as_array) {
            Some(values) => values.iter().collect::<Vec<_>>(),
            None if truthy(field(item, "starts_at")) => vec![item],
            None => Vec::new(),
        };
        for session in sessions {
            let timezone = item
                .get("time_zone")
                .filter(|v| !v.is_null())
                .unwrap_or_else(|| field(data, "time_zone"));
            let mut line = format!(
                "{} - {} | {}",
                printable(field(session, "starts_at")),
                printable(field(session, "ends_at")),
                printable(timezone),
            );
            if truthy(field(session, "released_at")) {
                line.push_str(" | freigegeben / released");
            }
            result.push(line);
        }
        result.push(format!(
            "Rechnungsstatus / Invoice state: {}",
            printable(
                item.get("invoice_status")
                    .filter(|v| !v.is_null())
                    .unwrap_or_else(|| field(item, "stage"))
            ),
        ));
    }
    result.push(String::new());
    for item in items(data, "totals") {
        result.push(format!(
            "Währung / Currency: {} | erwartet / expected: {} | abgeschlossen / completed: {} | abgerechnet / invoiced: {} | bezahlt / paid: {}",
            printable(field(item, "currency")), printable(field(item, "expected")),
            printable(field(item, "completed")), printable(field(item, "invoiced")), printable(field(item, "paid")),
        ));
    }
    for item in items(data, "approved_minutes") {
        result.push(format!(
            "Auftrag / Assignment {} | geprüfte Minuten / approved minutes: {}",
            printable(field(item, "claim_id")),
            printable(field(item, "minutes")),
        ));
    }
    result.push(String::new());
    result.push(format!("Nachweis-Hash / Record hash: {hash}"));
    result.push("Keine Steuerberechnung, Zahlung oder qualifizierte Signatur. / No tax calculation, payment or qualified signature.".to_owned());
    result
}
