//! Ported from `scripts/training-commercial-db-tests.mjs`.
//! Real PostgreSQL checks for component pricing, tenant-scoped presets and immutable claim evidence.

use std::collections::{BTreeMap, HashSet};

use serde_json::{Map, Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::random_uuid;

const MAX_CENTS: i128 = 999_999_999_999;

const COMPONENT_KINDS: &[&str] = &[
    "on_site",
    "travel",
    "mileage",
    "accommodation",
    "preparation",
    "examination",
    "assessment",
    "materials",
    "administration",
    "paid_travel_time",
    "cancellation",
    "other",
];

const COMPONENT_BASES: &[&str] = &[
    "course",
    "assignment",
    "session",
    "teaching_day",
    "teaching_hour",
    "teaching_unit",
    "physical_day",
    "physical_session",
    "kilometre",
    "night",
    "fixed_total",
    "agreed_quantity",
];

const COMMISSION_TREATMENTS: &[&str] = &["commission", "pass_through", "custom", "fixed_platform"];

const PHYSICAL_BASES: &[&str] = &[
    "physical_day",
    "physical_session",
    "assignment",
    "fixed_total",
];

fn parse_decimal(value: &str, places: usize) -> Option<i128> {
    let (whole, fraction) = match value.split_once('.') {
        Some((w, f)) => {
            if f.is_empty() || f.len() > places || !f.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            (w, f)
        }
        None => (value, ""),
    };
    if whole.is_empty() || whole.len() > 10 || !whole.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut digits = String::with_capacity(whole.len() + places);
    digits.push_str(whole);
    digits.push_str(fraction);
    for _ in fraction.len()..places {
        digits.push('0');
    }
    digits.parse::<i128>().ok()
}

fn json_number_to_decimal(val: &Value, places: usize) -> Option<i128> {
    match val {
        Value::Number(n) => parse_decimal(&n.to_string(), places),
        _ => None,
    }
}

fn rounded(n: i128, d: i128) -> i128 {
    (2 * n + d) / (2 * d)
}

fn money(cents: i128) -> Value {
    if cents % 100 == 0 {
        json!((cents / 100) as i64)
    } else {
        json!(cents as f64 / 100.0)
    }
}

fn units_json(n: i128, d: i128) -> Value {
    let micros = rounded(n * 1_000_000, d);
    if micros % 1_000_000 == 0 {
        json!((micros / 1_000_000) as i64)
    } else {
        json!(micros as f64 / 1_000_000.0)
    }
}

fn uses_manual_quantity(basis: &str) -> bool {
    matches!(basis, "kilometre" | "night" | "agreed_quantity")
}

fn uses_agreed_rate(treatment: &str) -> bool {
    matches!(treatment, "custom" | "fixed_platform")
}

fn allows_session_rates(kind: &str, basis: &str, treatment: &str) -> bool {
    kind == "on_site" && basis == "physical_session" && !uses_agreed_rate(treatment)
}

fn has_four_subsec_digits(s: &str) -> bool {
    let bytes = s.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] == b'.'
            && i + 4 < bytes.len()
            && bytes[i + 1..i + 5].iter().all(|b| b.is_ascii_digit())
        {
            return true;
        }
    }
    false
}

fn parse_iso_millis(raw: &str) -> Option<i128> {
    let dt = OffsetDateTime::parse(raw, &Rfc3339)
        .or_else(|_| {
            let normalized = if let Some(utc) = raw.strip_suffix("+00") {
                format!("{}Z", utc.replace(' ', "T"))
            } else {
                raw.replace(' ', "T")
            };
            OffsetDateTime::parse(&normalized, &Rfc3339)
        })
        .ok()?;
    Some(dt.unix_timestamp_nanos() / 1_000_000)
}

fn is_uuid_lower_or_any(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 36
        && b[8] == b'-'
        && b[13] == b'-'
        && b[18] == b'-'
        && b[23] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| matches!(i, 8 | 13 | 18 | 23) || c.is_ascii_hexdigit())
}

fn validate_training_plan_schema(plan: &Value) -> bool {
    let Some(obj) = plan.as_object() else {
        return false;
    };
    let Some(cfg) = obj.get("configuration").and_then(Value::as_object) else {
        return false;
    };
    let Some(unit_minutes) = cfg.get("unit_minutes").and_then(Value::as_i64) else {
        return false;
    };
    if !(1..=1440).contains(&unit_minutes) {
        return false;
    }
    let Some(components) = cfg.get("components").and_then(Value::as_array) else {
        return false;
    };
    if components.len() > 24 {
        return false;
    }
    for comp in components {
        let Some(c) = comp.as_object() else {
            return false;
        };
        if !c
            .get("kind")
            .and_then(Value::as_str)
            .is_some_and(|s| COMPONENT_KINDS.contains(&s))
        {
            return false;
        }
        if !c
            .get("label")
            .and_then(Value::as_str)
            .is_some_and(|s| s.encode_utf16().count() <= 160)
        {
            return false;
        }
        if !c
            .get("basis")
            .and_then(Value::as_str)
            .is_some_and(|s| COMPONENT_BASES.contains(&s))
        {
            return false;
        }
        if !c
            .get("treatment")
            .and_then(Value::as_str)
            .is_some_and(|s| COMMISSION_TREATMENTS.contains(&s))
        {
            return false;
        }
        if c.get("customer_rate").and_then(Value::as_str).is_none() {
            return false;
        }
        if let Some(ar) = c.get("agreed_rate")
            && !ar.is_string()
        {
            return false;
        }
        if let Some(q_val) = c.get("quantity")
            && !q_val.is_string()
        {
            return false;
        }
        if !c
            .get("reason")
            .and_then(Value::as_str)
            .is_some_and(|s| s.encode_utf16().count() <= 500)
        {
            return false;
        }
        if let Some(sr) = c.get("session_rates") {
            let Some(sr_map) = sr.as_object() else {
                return false;
            };
            if !sr_map
                .iter()
                .all(|(k, v)| is_uuid_lower_or_any(k) && v.is_string())
            {
                return false;
            }
        }
    }
    let Some(breaks) = obj.get("unpaid_breaks").and_then(Value::as_object) else {
        return false;
    };
    breaks.values().all(|v| as_int(v).is_some_and(|n| n >= 0))
}

fn as_int(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| {
        v.as_f64()
            .filter(|f| f.is_finite() && f.fract() == 0.0)
            .map(|f| f as i64)
    })
}

/// Rust port of `previewTrainingPlan` from `src/features/commercial/training-preview.ts`.
fn preview_training_plan(offer: &Value, plan: &Value) -> Option<Value> {
    let snapshot = offer.get("preview").filter(|v| !v.is_null())?;
    let offer_plan = offer.get("plan").filter(|v| !v.is_null())?;
    if offer.get("editable").and_then(Value::as_bool) != Some(true)
        || snapshot.get("currency") != offer.get("currency")
        || !validate_training_plan_schema(plan)
    {
        return None;
    }
    let cfg = plan.get("configuration")?.as_object()?;
    let plan_components = cfg.get("components")?.as_array()?;
    if plan_components.is_empty() {
        return None;
    }
    let unit_minutes = as_int(cfg.get("unit_minutes")?)? as i128;

    let base = json_number_to_decimal(snapshot.get("base_customer")?, 2)?;
    let fee = json_number_to_decimal(snapshot.get("base_lecturer")?, 2)?;
    if fee > base {
        return None;
    }

    let days = as_int(snapshot.get("teaching_days")?)?;
    let physical_days = as_int(snapshot.get("physical_days")?)?;
    if physical_days < 0 || days < physical_days {
        return None;
    }

    let sessions = offer.get("sessions")?.as_array()?;
    let ids: HashSet<&str> = sessions
        .iter()
        .filter_map(|s| s.get("id").and_then(Value::as_str))
        .collect();
    if ids.len() != sessions.len() {
        return None;
    }
    let unpaid_breaks = plan.get("unpaid_breaks")?.as_object()?;
    if unpaid_breaks.keys().any(|id| !ids.contains(id.as_str())) {
        return None;
    }
    let offer_breaks = offer_plan.get("unpaid_breaks")?.as_object()?;

    let mut physical: HashSet<&str> = HashSet::new();
    let mut minutes: i128 = 0;
    let mut previous_minutes: i128 = 0;
    for slot in sessions {
        let slot_id = slot.get("id")?.as_str()?;
        if slot.get("physical").and_then(Value::as_bool) == Some(true) {
            physical.insert(slot_id);
        }
        let starts_at = slot.get("starts_at")?.as_str()?;
        let ends_at = slot.get("ends_at")?.as_str()?;
        if has_four_subsec_digits(starts_at) || has_four_subsec_digits(ends_at) {
            return None;
        }
        let diff_ms = parse_iso_millis(ends_at)? - parse_iso_millis(starts_at)?;
        if diff_ms <= 0 || diff_ms % 60_000 != 0 {
            return None;
        }
        let duration = diff_ms / 60_000;
        let pause = unpaid_breaks.get(slot_id).and_then(as_int).unwrap_or(0) as i128;
        if pause > duration || pause > 999_999 {
            return None;
        }
        minutes += duration - pause;
        let prev_pause = offer_breaks.get(slot_id).and_then(as_int).unwrap_or(0) as i128;
        previous_minutes += duration - prev_pause;
    }
    if previous_minutes != as_int(snapshot.get("paid_teaching_minutes")?)? as i128 {
        return None;
    }

    let snapshot_components = snapshot.get("components")?.as_array()?;
    let mut components: Vec<Value> = Vec::with_capacity(plan_components.len());
    let mut customer = base;
    let mut lecturer = fee;
    let mut onsite = false;

    for line in plan_components {
        let line_obj = line.as_object()?;
        let basis = line_obj.get("basis")?.as_str()?;
        let treatment = line_obj.get("treatment")?.as_str()?;
        let kind = line_obj.get("kind")?.as_str()?;
        let label = line_obj.get("label")?.as_str()?;
        let reason = line_obj.get("reason")?.as_str()?;
        let rate = parse_decimal(line_obj.get("customer_rate")?.as_str()?, 2)?;
        if kind == "other" && label.trim().is_empty() {
            return None;
        }
        if kind == "on_site" {
            if onsite || !PHYSICAL_BASES.contains(&basis) {
                return None;
            }
            onsite = true;
        }
        if uses_manual_quantity(basis) != line_obj.contains_key("quantity")
            || uses_agreed_rate(treatment) != line_obj.contains_key("agreed_rate")
        {
            return None;
        }
        let mut n: i128 = 1;
        let mut d: i128 = 1;
        match basis {
            "course" => {
                if !snapshot_components
                    .iter()
                    .any(|row| row.get("basis").and_then(Value::as_str) == Some("course"))
                {
                    return None;
                }
            }
            "session" => n = ids.len() as i128,
            "physical_session" => n = physical.len() as i128,
            "teaching_day" => n = days as i128,
            "physical_day" => n = physical_days as i128,
            "teaching_hour" => {
                n = minutes;
                d = 60;
            }
            "teaching_unit" => {
                n = minutes;
                d = unit_minutes;
            }
            "night" | "kilometre" | "agreed_quantity" => {
                let qty_str = line_obj
                    .get("quantity")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let qty = parse_decimal(qty_str, 3)?;
                if reason.trim().is_empty()
                    || qty == 0
                    || qty > 100_000_000
                    || (basis == "night" && qty % 1000 != 0)
                {
                    return None;
                }
                n = qty;
                d = 1000;
            }
            _ => {}
        }
        if kind == "on_site" && physical.is_empty() {
            n = 0;
        }
        let recurring = (n * 10_i128.pow(16)) % d != 0;
        if recurring && (n > 9999 * d || rate > 100_000_000 || 2 * ((n * rate) % d) == d) {
            return None;
        }
        let mut gross = rounded(n * rate, d);
        if let Some(session_rates) = line_obj.get("session_rates").and_then(Value::as_object) {
            if !allows_session_rates(kind, basis, treatment) || reason.trim().is_empty() {
                return None;
            }
            for (id, value) in session_rates {
                let override_rate = parse_decimal(value.as_str()?, 2)?;
                if !physical.contains(id.as_str()) {
                    return None;
                }
                gross += override_rate - rate;
            }
        }
        let mut net = gross;
        if treatment == "commission" {
            net = if base == 0 {
                0
            } else {
                rounded(gross * fee, base)
            };
        }
        if uses_agreed_rate(treatment) {
            let agreed = parse_decimal(line_obj.get("agreed_rate").and_then(Value::as_str)?, 2)?;
            if reason.trim().is_empty() || agreed > rate {
                return None;
            }
            if recurring && 2 * ((n * agreed) % d) == d {
                return None;
            }
            let allocated = rounded(n * agreed, d);
            net = if treatment == "custom" {
                allocated
            } else {
                gross - allocated
            };
        }
        customer += gross;
        lecturer += net;
        if customer > MAX_CENTS || lecturer > MAX_CENTS {
            return None;
        }
        let mut projected = line_obj.clone();
        projected.insert("units".to_owned(), units_json(n, d));
        projected.insert("customer_amount".to_owned(), money(gross));
        projected.insert("lecturer_amount".to_owned(), money(net));
        projected.insert("platform_amount".to_owned(), money(gross - net));
        components.push(Value::Object(projected));
    }

    let mut out: Map<String, Value> = snapshot.as_object()?.clone();
    out.insert("components".to_owned(), Value::Array(components));
    out.insert("paid_teaching_minutes".to_owned(), json!(minutes as i64));
    out.insert("customer_total".to_owned(), money(customer));
    out.insert("lecturer_total".to_owned(), money(lecturer));
    out.insert("platform_total".to_owned(), money(customer - lecturer));
    Some(Value::Object(out))
}

fn json_eq_js(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(na), Value::Number(nb)) => {
            if na == nb {
                return true;
            }
            match (na.as_f64(), nb.as_f64()) {
                (Some(fa), Some(fb)) => fa == fb,
                _ => false,
            }
        }
        (Value::Array(aa), Value::Array(ab)) => {
            aa.len() == ab.len() && aa.iter().zip(ab.iter()).all(|(x, y)| json_eq_js(x, y))
        }
        (Value::Object(oa), Value::Object(ob)) => {
            oa.len() == ob.len()
                && oa
                    .iter()
                    .all(|(k, v)| ob.get(k).is_some_and(|vb| json_eq_js(v, vb)))
        }
        _ => a == b,
    }
}

fn assert_json_eq_js(left: &Value, right: &Value, label: &str) {
    assert!(
        json_eq_js(left, right),
        "{label}: expected {left} == {right}"
    );
}

fn component(kind: &str, basis: &str, customer_rate: &str, extra: Value) -> Value {
    let mut obj = match json!({
        "kind": kind,
        "basis": basis,
        "customer_rate": customer_rate,
        "label": "",
        "treatment": "pass_through",
        "reason": "",
    }) {
        Value::Object(m) => m,
        _ => unreachable!(),
    };
    if let Value::Object(ext) = extra {
        for (k, v) in ext {
            obj.insert(k, v);
        }
    }
    Value::Object(obj)
}

fn assert_err_matches(res: Result<impl std::fmt::Debug, QaError>, pat: &str) {
    let err = res.expect_err(&format!("expected error matching {pat}"));
    assert!(err.matches(pat), "expected {pat}, got {err}");
}

#[tokio::test]
async fn db_training_commercial() {
    if !qa::require_portal_test_mode("db_training_commercial") {
        return;
    }

    with_default_test_database("training_commercial", |db: std::sync::Arc<TestDatabase>| async move {
        let admin = random_uuid();
        let management = random_uuid();
        let lecturer = random_uuid();
        let peer = random_uuid();
        let customer = random_uuid();
        let organisation = random_uuid();
        let other_organisation = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let job = random_uuid();

        db.sql(&format!(
            "
    insert into auth.users(id) values ('{admin}'),('{management}'),('{lecturer}'),('{peer}'),('{customer}');
    insert into public.user_roles(user_id, role) values ('{admin}','admin'),('{management}','management'),
      ('{lecturer}','lecturer'),('{peer}','lecturer'),('{customer}','client');
    insert into public.organisations(id,name) values ('{organisation}','Fictional training customer'),
      ('{other_organisation}','Second fictional customer');
    insert into public.client_organisation_memberships(user_id,organisation_id) values ('{customer}','{organisation}');
    insert into public.course_templates(id,title) values ('{template}','Fictional course');
    insert into public.course_runs(id,template_id,organisation_id) values ('{run}','{template}','{organisation}');
    insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,time_zone,status,amount,total_amount,
      currency,rate_unit,terms,requires_contract) values (
      '{job}','{run}','Fictional commissioned training','Fictional training customer','onsite',
      'Australia/Brisbane','published',0,0,'EUR','fixed_total','Fixture agreement',false);
    insert into public.job_sessions(job_id,starts_at,ends_at) values
      ('{job}','2040-01-01 00:00Z','2040-01-01 03:00Z'),
      ('{job}','2040-01-01 04:00Z','2040-01-01 06:00Z'),
      ('{job}','2040-01-02 01:00Z','2040-01-02 03:00Z');
  "
        ))
        .await?;

        takeover_lecturer_fixtures(&db, &[&lecturer], true).await?;
        db.actor(
            &admin,
            &format!("select public.set_job_commission('{job}',2000,2000,20)"),
        )
        .await?;

        let read_offers = |user: &str| {
            let db = db.clone();
            let user = user.to_owned();
            async move { db.actor_json(&user, "select public.job_offers()").await }
        };
        let read_quote = |user: &str| {
            let job = job.clone();
            let fut = read_offers(user);
            async move {
                let offers = fut.await?;
                let found = offers
                    .as_array()
                    .and_then(|arr| arr.iter().find(|row| row["id"].as_str() == Some(&job)))
                    .cloned()
                    .ok_or_else(|| QaError::new("job not found in job_offers"))?;
                Ok::<Value, QaError>(found)
            }
        };

        let original = read_quote(&lecturer).await?;
        assert_json_eq_js(&original["total_amount"], &json!(1600), "original.total_amount");

        let call = |id: &str, action: &str, version: Option<i64>, payload: Option<Value>| {
            let db = db.clone();
            let id = id.to_owned();
            let job = job.clone();
            let action = action.to_owned();
            async move {
                let ver_sql = version.map_or_else(|| "null".to_owned(), |v| v.to_string());
                let pay_sql = match payload {
                    Some(p) => q(&serde_json::to_string(&p)?),
                    None => "null".to_owned(),
                };
                db.actor_json(
                    &id,
                    &format!(
                        "select public.training_offer_compensation('{job}','{action}',{ver_sql},{pay_sql})"
                    ),
                )
                .await
            }
        };

        let existing = call(&admin, "read", None, None).await?;
        assert_eq!(existing["plan"], Value::Null);
        assert_eq!(existing["editable"], json!(true));

        let session0_id = existing["sessions"][0]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing session 0 id"))?
            .to_owned();
        let session1_id = existing["sessions"][1]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing session 1 id"))?
            .to_owned();
        let terms_version = existing["terms_version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing terms_version"))?;

        let configuration = json!({
            "unit_minutes": 60,
            "components": [
                component("on_site", "physical_day", "75.00", json!({})),
                component("travel", "fixed_total", "150.00", json!({})),
            ],
        });
        let mut unpaid_breaks_map = BTreeMap::new();
        unpaid_breaks_map.insert(session0_id.clone(), 30);
        let payload = json!({
            "configuration": configuration,
            "unpaid_breaks": unpaid_breaks_map,
        });

        let before = call(&admin, "preview", Some(terms_version), Some(payload.clone())).await?;
        assert_eq!(before["preview"]["paid_teaching_minutes"].as_f64(), Some(390.0));
        assert_eq!(before["preview"]["teaching_days"], json!(2));
        assert_eq!(before["preview"]["physical_days"], json!(2));
        let before_comp_pairs: Vec<Value> = before["preview"]["components"]
            .as_array()
            .ok_or_else(|| QaError::new("expected preview.components"))?
            .iter()
            .map(|c| json!([c["units"], c["lecturer_amount"]]))
            .collect();
        assert_json_eq_js(
            &Value::Array(before_comp_pairs),
            &json!([[2, 150], [1, 150]]),
            "before.preview.components",
        );
        assert_json_eq_js(
            &before["preview"]["customer_total"],
            &json!(2300),
            "before.preview.customer_total",
        );
        assert_json_eq_js(
            &before["preview"]["lecturer_total"],
            &json!(1900),
            "before.preview.lecturer_total",
        );
        assert_json_eq_js(
            &before["preview"]["platform_total"],
            &json!(400),
            "before.preview.platform_total",
        );
        assert_eq!(read_quote(&lecturer).await?, original);

        assert_err_matches(
            call(&lecturer, "read", None, None).await,
            "Gross finance access required",
        );
        assert_err_matches(
            call(&management, "preview", Some(terms_version), Some(payload.clone())).await,
            "Gross finance access required",
        );
        assert_err_matches(
            call(
                &admin,
                "preview",
                Some(terms_version),
                Some(json!({
                    "configuration": configuration,
                    "unpaid_breaks": { session0_id.clone(): 181 },
                })),
            )
            .await,
            "Invalid unpaid session break",
        );
        assert_err_matches(
            call(
                &admin,
                "preview",
                Some(terms_version),
                Some(json!({
                    "configuration": {
                        "unit_minutes": 60,
                        "components": [
                            configuration["components"][0],
                            configuration["components"][1],
                            configuration["components"][0],
                        ],
                    },
                    "unpaid_breaks": payload["unpaid_breaks"],
                })),
            )
            .await,
            "One on-site allowance",
        );

        let override_quote = call(
            &admin,
            "preview",
            Some(terms_version),
            Some(json!({
                "unpaid_breaks": payload["unpaid_breaks"],
                "configuration": {
                    "unit_minutes": 60,
                    "components": [
                        component(
                            "on_site",
                            "physical_session",
                            "75.00",
                            json!({
                                "session_rates": { session0_id.clone(): "125.00" },
                                "reason": "Fixture session rate agreement",
                            }),
                        ),
                    ],
                },
            })),
        )
        .await?;
        assert_json_eq_js(
            &override_quote["preview"]["components"][0]["lecturer_amount"],
            &json!(275),
            "override.preview.components[0].lecturer_amount",
        );

        assert_err_matches(
            call(
                &admin,
                "preview",
                Some(terms_version),
                Some(json!({
                    "unpaid_breaks": payload["unpaid_breaks"],
                    "configuration": {
                        "unit_minutes": 60,
                        "components": [
                            component(
                                "on_site",
                                "physical_session",
                                "75",
                                json!({
                                    "session_rates": { random_uuid(): "125.00" },
                                    "reason": "Another session",
                                }),
                            ),
                        ],
                    },
                })),
            )
            .await,
            "Only physical sessions of this offer",
        );

        let rounding = call(
            &admin,
            "preview",
            Some(terms_version),
            Some(json!({
                "unpaid_breaks": payload["unpaid_breaks"],
                "configuration": {
                    "unit_minutes": 60,
                    "components": [
                        component("preparation", "teaching_hour", "0.15", json!({
                            "treatment": "commission",
                        })),
                        component("accommodation", "night", "12.31", json!({
                            "quantity": "2",
                            "treatment": "fixed_platform",
                            "agreed_rate": "0.21",
                            "reason": "Fixture agreement",
                        })),
                        component("mileage", "kilometre", "0.21", json!({
                            "quantity": "0.25",
                            "treatment": "custom",
                            "agreed_rate": "0.15",
                            "reason": "Fixture agreement",
                        })),
                    ],
                },
            })),
        )
        .await?;
        let rounding_triples: Vec<Value> = rounding["preview"]["components"]
            .as_array()
            .ok_or_else(|| QaError::new("expected rounding.preview.components"))?
            .iter()
            .map(|x| json!([x["customer_amount"], x["lecturer_amount"], x["platform_amount"]]))
            .collect();
        assert_json_eq_js(
            &Value::Array(rounding_triples),
            &json!([[0.98, 0.78, 0.2], [24.62, 24.2, 0.42], [0.05, 0.04, 0.01]]),
            "rounding.preview.components",
        );

        let adjusted = call(
            &admin,
            "preview",
            Some(terms_version),
            Some(json!({
                "configuration": {
                    "unit_minutes": 45,
                    "components": [
                        component("preparation", "teaching_unit", "51.25", json!({
                            "treatment": "commission",
                        })),
                        component("materials", "session", "12.55", json!({})),
                    ],
                },
                "unpaid_breaks": { session1_id: 15 },
            })),
        )
        .await?;

        for quote in [&before, &override_quote, &rounding, &adjusted] {
            let local_preview = preview_training_plan(&before, &quote["plan"])
                .ok_or_else(|| QaError::new("preview_training_plan unexpectedly returned None"))?;
            assert_json_eq_js(&local_preview, &quote["preview"], "preview_training_plan match");
        }
        assert_eq!(preview_training_plan(&existing, &payload), None);
        // 410 minutes at three cents/hour yields a repeating 6.8333 hours
        // immediately adjacent to a half-cent rounding boundary.
        assert_eq!(
            preview_training_plan(
                &before,
                &json!({
                    "configuration": {
                        "unit_minutes": 45,
                        "components": [component("preparation", "teaching_hour", "0.03", json!({}))],
                    },
                    "unpaid_breaks": { session0_id.clone(): 10 },
                }),
            ),
            None
        );
        assert_eq!(
            preview_training_plan(
                &before,
                &json!({
                    "configuration": configuration,
                    "unpaid_breaks": { session0_id: 181 },
                }),
            ),
            None
        );
        println!(
            "PASS Finance-only preview, local on-site day deduplication, unpaid breaks and exact component rounding"
        );

        let preset_call = |user: &str,
                           organisation_id: &str,
                           action: &str,
                           preset_id: Option<&str>,
                           revision: Option<i64>,
                           preset_payload: Option<Value>| {
            let db = db.clone();
            let user = user.to_owned();
            let organisation_id = organisation_id.to_owned();
            let action = action.to_owned();
            let preset_id = preset_id.map(str::to_owned);
            async move {
                let pid_sql = preset_id.as_deref().map_or_else(|| "null".to_owned(), q);
                let rev_sql = revision.map_or_else(|| "null".to_owned(), |r| r.to_string());
                let pay_sql = match preset_payload {
                    Some(p) => q(&serde_json::to_string(&p)?),
                    None => "null".to_owned(),
                };
                let args = [
                    q(&organisation_id),
                    q(&action),
                    pid_sql,
                    rev_sql,
                    pay_sql,
                ];
                db.actor_json(
                    &user,
                    &format!("select public.training_commercial_presets({})", args.join(",")),
                )
                .await
            }
        };

        let preset_payload = json!({
            "name": "Classroom terms",
            "currency": "EUR",
            "configuration": configuration,
        });
        let preset = preset_call(
            &admin,
            &organisation,
            "save",
            None,
            Some(0),
            Some(preset_payload.clone()),
        )
        .await?;
        let preset_id = preset["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing preset id"))?
            .to_owned();
        let preset_rev = preset["revision"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing preset revision"))?;
        assert_eq!(preset_rev, 1);
        assert_eq!(
            preset_call(&admin, &other_organisation, "list", None, None, None).await?,
            json!([])
        );
        assert_err_matches(
            preset_call(&customer, &organisation, "list", None, None, None).await,
            "Gross finance access required",
        );
        assert_err_matches(
            preset_call(
                &admin,
                &other_organisation,
                "save",
                Some(&preset_id),
                Some(1),
                Some(preset_payload.clone()),
            )
            .await,
            "changed or is unavailable",
        );
        assert_err_matches(
            preset_call(
                &admin,
                &organisation,
                "save",
                Some(&preset_id),
                Some(0),
                Some(preset_payload.clone()),
            )
            .await,
            "changed or is unavailable",
        );

        let saved = call(&admin, "save", Some(terms_version), Some(payload.clone())).await?;
        let saved_terms_version = saved["terms_version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing saved terms_version"))?;
        assert_eq!(saved_terms_version, terms_version + 1);
        assert_eq!(saved["plan"]["configuration"], preset["configuration"]);

        preset_call(
            &admin,
            &organisation,
            "save",
            Some(&preset_id),
            Some(1),
            Some(json!({
                "name": "Classroom terms",
                "currency": "EUR",
                "configuration": { "unit_minutes": 45, "components": [] },
            })),
        )
        .await?;
        preset_call(&admin, &organisation, "archive", Some(&preset_id), Some(2), None).await?;
        assert_eq!(
            preset_call(&admin, &organisation, "list", None, None, None).await?,
            json!([])
        );
        assert_eq!(call(&admin, "read", None, None).await?["plan"], saved["plan"]);
        let del_sel = db
            .sql(&format!(
                "select private.deletion_selector(private.deletion_scope('organisation','{organisation}'),'private.training_commercial_presets')"
            ))
            .await?;
        assert!(
            del_sel.contains(&format!("x.organisation_id='{organisation}'::uuid")),
            "unexpected deletion_selector: {del_sel}"
        );
        println!(
            "PASS Organisation isolation, stale revisions, archive and value-copy inheritance"
        );

        let revised = read_quote(&lecturer).await?;
        assert_json_eq_js(&revised["amount"], &json!(1900), "revised.amount");
        assert_json_eq_js(&revised["total_amount"], &json!(1900), "revised.total_amount");

        let claim_key = random_uuid();
        let claim = |version: i64| {
            let db = db.clone();
            let lecturer = lecturer.clone();
            let job = job.clone();
            let claim_key = claim_key.clone();
            async move {
                db.actor_json(
                    &lecturer,
                    &format!("select public.claim_job('{job}','{claim_key}',{version})"),
                )
                .await
            }
        };
        let orig_ver = original["terms_version"].as_i64().unwrap();
        let rev_ver = revised["terms_version"].as_i64().unwrap();
        assert_eq!(claim(orig_ver).await?["status"], json!("terms_changed"));
        let accepted = claim(rev_ver).await?;
        assert_eq!(accepted["status"], json!("confirmed"));
        let accepted_claim_id = accepted["claim_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing accepted claim_id"))?
            .to_owned();
        assert_eq!(
            claim(rev_ver).await?["claim_id"],
            json!(accepted_claim_id)
        );

        let finance_history = call(&admin, "read", None, None).await?;
        assert_eq!(finance_history["editable"], json!(false));
        assert_json_eq_js(
            &finance_history["accepted"][0]["snapshot"]["customer_total"],
            &json!(2300),
            "financeHistory.accepted[0].snapshot.customer_total",
        );
        assert_err_matches(
            call(&admin, "save", Some(saved_terms_version), Some(payload)).await,
            "reload before configuring",
        );

        let own_receipt = |user: &str| {
            let db = db.clone();
            let user = user.to_owned();
            let claim_id = accepted_claim_id.clone();
            async move {
                db.actor_json(
                    &user,
                    &format!(
                        "select coalesce(public.training_assignment_compensation('{claim_id}'),'null'::jsonb)"
                    ),
                )
                .await
            }
        };
        assert_json_eq_js(
            &own_receipt(&lecturer).await?,
            &json!({
                "currency": "EUR",
                "base_amount": 1600,
                "total_amount": 1900,
                "components": [
                    {
                        "kind": "on_site",
                        "label": "",
                        "basis": "physical_day",
                        "units": 2,
                        "amount": 150,
                    },
                    {
                        "kind": "travel",
                        "label": "",
                        "basis": "fixed_total",
                        "units": 1,
                        "amount": 150,
                    },
                ],
            }),
            "ownReceipt(lecturer)",
        );
        assert_eq!(own_receipt(&peer).await?, Value::Null);
        assert_eq!(own_receipt(&customer).await?, Value::Null);
        assert_eq!(
            db.sql(&format!(
                "select gross_total_amount||':'||lecturer_net_total_amount||':'||platform_total_amount
    from private.claim_revenue_ledger where claim_id='{accepted_claim_id}'"
            ))
            .await?,
            "2300.00:1900.00:400.00"
        );
        println!(
            "PASS Stale consent rejection, real acceptance, idempotence, settlement totals and own-only immutable evidence"
        );

        let new_run = random_uuid();
        db.sql(&format!(
            "
    insert into public.course_runs(id,template_id,organisation_id,delivery_type,time_zone,published)
    values ('{new_run}','{template}','{organisation}','onsite','Australia/Brisbane',false);
    insert into public.course_sessions(course_run_id,starts_at,ends_at)
    values ('{new_run}','2040-02-01 00:00Z','2040-02-01 04:00Z');
  "
        ))
        .await?;
        let source = db
            .actor_json(
                &admin,
                &format!("select public.course_run_job_defaults('{new_run}')"),
            )
            .await?;
        let stage_payload = json!({
            "source_revision": source["source_revision"],
            "currency": "EUR",
            "rate_unit": "fixed_total",
            "gross_amount": 350,
            "gross_total_amount": 350,
            "terms": "Fixture scheduled terms",
            "requires_contract": false,
            "claim_deadline": null,
            "status": "draft",
        });

        let active = preset_call(
            &admin,
            &organisation,
            "save",
            None,
            Some(0),
            Some(json!({
                "name": "Certified classroom",
                "currency": "EUR",
                "configuration": configuration,
                "base_rate": "350.00",
                "rate_unit": "fixed_total",
            })),
        )
        .await?;
        assert_eq!(active["base_rate"], json!("350.00"));
        let active_id = active["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing active.id"))?
            .to_owned();
        let active_rev = active["revision"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing active.revision"))?;

        let use_preset = |ref_id: &str, revision: i64, key: &str, body: &Value| {
            let db = db.clone();
            let admin = admin.clone();
            let new_run = new_run.clone();
            let ref_id = ref_id.to_owned();
            let key = key.to_owned();
            let body = body.clone();
            async move {
                let body_q = q(&serde_json::to_string(&body)?);
                db.actor(
                    &admin,
                    &format!(
                        "select public.create_training_offer_from_preset('{new_run}',{body_q},20,'{key}','{ref_id}',{revision})"
                    ),
                )
                .await
            }
        };

        let stage_key = random_uuid();
        assert_err_matches(
            use_preset(&preset_id, preset_rev, &stage_key, &stage_payload).await,
            "matching customer preset required",
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.jobs where course_run_id='{new_run}'"
            ))
            .await?,
            "0"
        );
        let staged = use_preset(&active_id, active_rev, &stage_key, &stage_payload).await?;
        assert_eq!(
            db.sql(&format!(
                "select training_creation_preset->>'id' from private.job_commission_offers where job_id='{staged}'"
            ))
            .await?,
            active_id
        );
        assert_eq!(
            db.sql(&format!(
                "select training_components->'configuration'->>'unit_minutes' from private.job_commission_offers where job_id='{staged}'"
            ))
            .await?,
            "60"
        );
        preset_call(
            &admin,
            &organisation,
            "archive",
            Some(&active_id),
            Some(active_rev),
            None,
        )
        .await?;
        assert_eq!(
            use_preset(&active_id, active_rev, &stage_key, &stage_payload).await?,
            staged
        );
        let mut modified_payload = stage_payload.clone();
        modified_payload["gross_amount"] = json!(351);
        modified_payload["gross_total_amount"] = json!(351);
        assert_err_matches(
            use_preset(&active_id, active_rev, &stage_key, &modified_payload).await,
            "idempotency conflict",
        );
        println!("PASS Atomic course offer plus preset and safe retry after preset archival");
        Ok(())
    })
    .await
    .expect("db_training_commercial failed");
}
