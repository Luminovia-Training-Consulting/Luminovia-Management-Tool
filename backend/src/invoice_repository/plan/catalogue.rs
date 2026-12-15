use super::*;
use crate::invoice_repository::{editor, exchange, import_orders};
mod offer;
pub(super) mod package;
fn keys(v: &Value, fields: &str) -> Result<()> {
    if v.as_object()
        .ok_or(BAD)?
        .keys()
        .any(|k| !fields.split_ascii_whitespace().any(|f| f == k))
    {
        return Err(BAD);
    }
    Ok(())
}
fn uuid(v: &Value) -> Result<String> {
    id(v.as_str().ok_or(BAD)?)
}
async fn company(db: &mut PgConnection, value: &Value) -> Result<String> {
    let dest = uuid(value)?;
    sqlx::query("select set_config('luminovia.plan_company',$1,true)")
        .bind(&dest)
        .execute(&mut *db)
        .await?;
    sqlx::query("select id from private.plan_cat_company for share")
        .fetch_optional(db)
        .await?
        .ok_or(BAD)?;
    Ok(dest)
}
async fn template(db: &mut PgConnection, value: &Value) -> Result<()> {
    sqlx::query("select id from private.plan_cat_templates where id=$1::text::uuid for share")
        .bind(uuid(value)?)
        .fetch_optional(db)
        .await?
        .ok_or(BAD)?;
    Ok(())
}
async fn create(db: &mut PgConnection, mut v: Value, kind: &str, key: &str) -> Result<String> {
    sqlx::query("select id from private.plan_cat_account for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let a = sqlx::query("select * from private.plan_cat_actor")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let (permit, allowed, required) = match kind {
        "company" => (
            "companies",
            "name country time_zone industry city tags private_notes assignment_customer_visibility",
            "name",
        ),
        "course_template" => (
            "courses",
            "title description syllabus prerequisites topic_ids owner_organisation_id exam_required planning_budget",
            "title",
        ),
        "course_run" => (
            "courses",
            "template_id organisation_id time_zone delivery_type venue teaching_language sessions exam_required",
            "template_id sessions",
        ),
        "job" if v.get("run_id").is_some() => (
            "jobs",
            "organisation_id publish run_id run_revision offer",
            "organisation_id run_revision offer",
        ),
        "job" => (
            "jobs",
            "organisation_id publish package",
            "organisation_id package",
        ),
        _ => return Err(BAD),
    };
    if !a.try_get::<bool, _>(permit)? {
        return Err(DENIED);
    }
    keys(&v, allowed)?;
    if required
        .split_ascii_whitespace()
        .any(|k| v.get(k).is_none())
    {
        return Err(BAD);
    }
    if kind == "job" {
        let company = uuid(&v["organisation_id"])?;
        let publish = v
            .get("publish")
            .map(|v| v.as_bool().ok_or(BAD))
            .transpose()?
            .unwrap_or(false);
        return if v.get("run_id").is_some() {
            offer::linked(db, &company, key, publish, &v, &a).await
        } else {
            package::import(db, &company, key, publish, &v["package"], &a).await
        };
    }
    for (k, val) in v.as_object().ok_or(BAD)? {
        crate::invoice_repository::catalogue::records::validate::field(k, val)?;
    }
    if kind == "company" {
        let policy = v
            .as_object_mut()
            .ok_or(BAD)?
            .remove("assignment_customer_visibility");
        let target =
            uuid(&call(db, "save_organisation", json!({"p_id":null,"p_payload":v})).await?)?;
        if let Some(p) = policy {
            call(db,"save_organisation_assignment_customer_settings",json!({"p_organisation_id":target,"p_mode":p["mode"],"p_lead_hours":p["lead_hours"],"p_expected_revision":0})).await?;
        }
        return Ok(target);
    }
    let is_template = kind == "course_template";
    let org = &v[if is_template {
        "owner_organisation_id"
    } else {
        "organisation_id"
    }];
    if !org.is_null() {
        company(db, org).await?;
    }
    if !is_template {
        template(db, &v["template_id"]).await?;
        let fields = v.as_object_mut().ok_or(BAD)?;
        fields.entry("organisation_id").or_insert(Value::Null);
        fields.entry("time_zone").or_insert(json!("Europe/Berlin"));
        fields.entry("delivery_type").or_insert(json!("online"));
    }
    editor::create_record(db, is_template, v).await
}
async fn job(db: &mut PgConnection, target: &str) -> Result<Value> {
    let s = call(db, "job_direct_edit_snapshot", json!({"p_job_id":target})).await?;
    let net = s["can_edit_compensation"] == true;
    let gross = s["can_edit_gross"] == true;
    let mut editable = s["fields"]
        .as_object()
        .ok_or(BAD)?
        .keys()
        .filter(|k| {
            if !s["assignment_id"].is_null()
                && matches!(
                    k.as_str(),
                    "currency" | "time_zone" | "delivery_type" | "requires_contract" | "topic_ids"
                )
            {
                return false;
            }
            match k.as_str() {
                "status" => false,
                "amount" | "total_amount" => net,
                "gross_amount" | "gross_total_amount" => gross,
                "rate_unit" | "currency" => net || gross,
                _ => true,
            }
        })
        .collect::<Vec<_>>();
    editable.sort_unstable();
    Ok(
        json!({"id":target,"revision":s["version"].as_i64().ok_or(BAD)?.to_string(),"values":s["fields"],"editable":editable}),
    )
}
pub(super) async fn apply(db: &mut PgConnection, op: Operation<'_>) -> Result<Value> {
    sqlx::query("select actor from private.plan_cat_actor")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let mut v = op.values;
    let kind = op.kind;
    if !matches!(
        kind,
        "company" | "company_lms" | "lecturer" | "course_template" | "course_run" | "job"
    ) || !v.is_object()
        || canonical(&v).len() > 196608
    {
        return Err(BAD);
    }
    let target = match op.action {
        "read" if op.revision.is_none() && v == json!({}) => id(op.id.ok_or(BAD)?)?,
        "create" if op.id.is_none() && op.revision.is_none() => {
            create(db, v, kind, op.request).await?
        }
        "archive" | "update" => {
            let target = id(op.id.ok_or(BAD)?)?;
            let rev = op.revision.ok_or(BAD)?;
            let archive = op.action == "archive";
            if kind != "job" {
                if archive {
                    if !matches!(kind, "company" | "course_template" | "course_run")
                        || v != json!({})
                    {
                        return Err(BAD);
                    }
                    v = json!({"archived":true});
                }
                let s=call(db,"course_catalogue_json_apply",json!({"p_kind":kind,"p_id":target,"p_revision":rev,"p_patch":v,"p_request_id":op.request})).await?;
                return snapshot(s);
            }
            let version = rev.parse::<i32>().map_err(|_| BAD)?;
            let reason = v
                .as_object_mut()
                .ok_or(BAD)?
                .remove("reason")
                .unwrap_or(Value::Null);
            if version < 1
                || version.to_string() != rev
                || !(reason.is_null() || reason.is_string())
                || archive != (v == json!({}))
            {
                return Err(BAD);
            }
            if archive {
                v = json!({"status":"archived"})
            }
            call(db,"apply_job_direct_edit",json!({"p_job_id":target,"p_expected_version":version,"p_request_id":op.request,"p_payload":v,"p_reason":reason})).await?;
            target
        }
        _ => return Err(BAD),
    };
    if kind == "job" {
        return job(db, &target).await;
    }
    snapshot(
        call(
            db,
            "course_catalogue_json_read",
            json!({"p_kind":kind,"p_id":target}),
        )
        .await?,
    )
}
fn snapshot(mut s: Value) -> Result<Value> {
    s.as_object_mut().ok_or(BAD)?.remove("kind");
    Ok(s)
}
async fn topics(db: &mut PgConnection, items: Option<&Value>) -> Result<Vec<String>> {
    let Some(items) = items else {
        return Ok(vec![]);
    };
    let list = items.as_array().ok_or(BAD)?;
    if list.len() > 50 {
        return Err(BAD);
    }
    let mut labels = Vec::with_capacity(list.len());
    for item in list {
        keys(item, "kind label_de label_en")?;
        let field = |k: &str, n: usize| -> Result<&str> {
            let text = item[k].as_str().ok_or(BAD)?.trim_matches(' ');
            if !(1..=n).contains(&text.chars().count()) {
                return Err(BAD);
            }
            Ok(text)
        };
        labels.push((
            field("kind", 80)?,
            field("label_de", 200)?,
            field("label_en", 200)?,
        ));
    }
    if labels.is_empty() {
        return Ok(Vec::new());
    }
    labels.sort_unstable();
    if labels.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(BAD);
    }
    let kinds: Vec<_> = labels.iter().map(|x| x.0).collect();
    let de: Vec<_> = labels.iter().map(|x| x.1).collect();
    let en: Vec<_> = labels.iter().map(|x| x.2).collect();
    // Preserve the sorted request order while locking matching rows once.
    // A repeated or missing ordinal indicates an ambiguous or unknown label.
    let rows: Vec<(i64, String)> = sqlx::query_as(
        r#"select r.ord,t.id::text
           from unnest($1::text[],$2::text[],$3::text[]) with ordinality as r(kind,de,en,ord)
           join private.plan_cat_topics t on t.kind collate "C"=r.kind
             and t.label_de collate "C"=r.de and t.label_en collate "C"=r.en
           order by r.ord,t.id limit 51 for share of t"#,
    )
    .bind(kinds)
    .bind(de)
    .bind(en)
    .fetch_all(db)
    .await?;
    if rows.len() != labels.len() {
        return Err(BAD);
    }
    let mut ids = Vec::with_capacity(labels.len());
    let mut seen = std::collections::BTreeSet::new();
    for (position, (ord, id)) in rows.iter().enumerate() {
        if *ord != position as i64 + 1 || !seen.insert(id) {
            return Err(BAD);
        }
        ids.push(id.clone());
    }
    Ok(ids)
}
