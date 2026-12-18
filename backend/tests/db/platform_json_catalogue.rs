//! Ported from `scripts/platform-json-catalogue-db-tests.mjs`.
//! Tests the private platform driver on real scoped native records and actions.

use std::str::FromStr;

use serde_json::{Value, json};

use crate::qa::{
    self, QaError,
    academy::format_utc_millis,
    db::{TestDatabase, q, with_default_test_database},
    util::random_uuid,
};

fn assert_rejects_with(res: Result<impl std::fmt::Debug, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

fn to_utc_iso_millis(raw: &str) -> Result<String, QaError> {
    let ts = jiff::Timestamp::from_str(raw)
        .map_err(|e| QaError::new(format!("invalid timestamp '{raw}': {e}")))?;
    let ms = i64::try_from(ts.as_nanosecond() / 1_000_000)
        .map_err(|_| QaError::new("timestamp ms out of i64 range"))?;
    format_utc_millis(ms)
}

fn literal(value: Option<&str>) -> String {
    value.map(q).unwrap_or_else(|| "null".to_owned())
}

// The driver is deliberately ungranted. The fixture emulates the dispatcher's
// SQL execution role while retaining the actual signed actor ID for native gates.
async fn delegate(
    db: &TestDatabase,
    who: &str,
    action: &str,
    kind: &str,
    id: Option<&str>,
    revision: Option<&str>,
    values: &Value,
) -> Result<Value, QaError> {
    let claims = json!({ "sub": who, "role": "authenticated" }).to_string();
    let request = random_uuid();
    let call_sql = format!(
        "select private.platform_json_catalogue({},{},{},{},{}::jsonb,{})",
        q(action),
        q(kind),
        literal(id),
        literal(revision),
        q(&values.to_string()),
        q(&request),
    );
    db.sql_json(&format!(
        "begin;\n\
         set local request.jwt.claims={};\n\
         {call_sql};\n\
         commit;",
        q(&claims),
    ))
    .await
}

fn str_field<'a>(val: &'a Value, key: &str) -> &'a str {
    val[key].as_str().expect("string field")
}

#[tokio::test]
async fn db_platform_json_catalogue() {
    if !qa::require_portal_test_mode("db_platform_json_catalogue") {
        return;
    }

    with_default_test_database("platform_json_catalogue", |db| async move {
        let admin = random_uuid();
        let manager = random_uuid();
        let lecturer = random_uuid();
        let participant = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id) values ({}),({}),({}),({});\n\
             insert into public.user_roles(user_id,role) values\n\
               ({},'admin'),({},'management'),({},'lecturer'),({},'participant');",
            q(&admin),
            q(&manager),
            q(&lecturer),
            q(&participant),
            q(&admin),
            q(&manager),
            q(&lecturer),
            q(&participant),
        ))
        .await?;

        let empty = json!({});
        assert_rejects_with(
            delegate(
                &db,
                &participant,
                "create",
                "company",
                None,
                None,
                &json!({ "name": "Private campus" }),
            )
            .await,
            "42501",
        );
        assert_rejects_with(
            delegate(
                &db,
                &manager,
                "create",
                "lecturer",
                None,
                None,
                &json!({ "display_name": "Fictional account" }),
            )
            .await,
            "22023",
        );
        assert_rejects_with(
            delegate(
                &db,
                &manager,
                "create",
                "company",
                None,
                None,
                &json!({ "name": "Extra fields", "private_role": "admin" }),
            )
            .await,
            "22023",
        );

        let company = delegate(
            &db,
            &manager,
            "create",
            "company",
            None,
            None,
            &json!({
                "name": "Fictional platform company",
                "city": "Fictional city",
                "assignment_customer_visibility": { "mode": "scheduled", "lead_hours": 48 },
            }),
        )
        .await?;
        let mut keys: Vec<&str> = company
            .as_object()
            .expect("company object")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, vec!["editable", "id", "revision", "values"]);
        assert!(
            company["editable"]
                .as_array()
                .expect("editable array")
                .iter()
                .any(|v| v == "name")
        );
        assert_eq!(
            company["values"]["assignment_customer_visibility"]["lead_hours"],
            48
        );
        assert_eq!(company["values"]["archived"], false);

        let company_id = str_field(&company, "id");
        let company_rev = str_field(&company, "revision");
        assert_eq!(
            delegate(
                &db,
                &manager,
                "read",
                "company",
                Some(company_id),
                None,
                &empty,
            )
            .await?,
            company
        );
        let alternate = delegate(
            &db,
            &manager,
            "update",
            "company",
            Some(company_id),
            Some(company_rev),
            &json!({ "city": "Another fictional city" }),
        )
        .await?;
        assert_eq!(alternate["values"]["name"], company["values"]["name"]);
        assert_rejects_with(
            delegate(
                &db,
                &manager,
                "update",
                "company",
                Some(company_id),
                Some(company_rev),
                &json!({ "city": "Stale edit" }),
            )
            .await,
            "PT409",
        );

        let standard = delegate(
            &db,
            &manager,
            "read",
            "company_lms",
            Some(company_id),
            None,
            &empty,
        )
        .await?;
        assert!(
            standard["editable"]
                .as_array()
                .expect("editable array")
                .iter()
                .any(|v| v == "entitled")
        );
        let standard_rev = str_field(&standard, "revision");
        assert_rejects_with(
            delegate(
                &db,
                &participant,
                "update",
                "company_lms",
                Some(company_id),
                Some(standard_rev),
                &json!({ "entitled": true }),
            )
            .await,
            "42501",
        );
        let premium = delegate(
            &db,
            &manager,
            "update",
            "company_lms",
            Some(company_id),
            Some(standard_rev),
            &json!({ "entitled": true, "delegated": true }),
        )
        .await?;
        assert_eq!(
            premium["values"],
            json!({
                "entitled": true,
                "active": true,
                "delegated": true,
            })
        );
        assert_rejects_with(
            delegate(
                &db,
                &manager,
                "archive",
                "company_lms",
                Some(company_id),
                Some(str_field(&premium, "revision")),
                &empty,
            )
            .await,
            "22023",
        );

        let initial_lecturer = delegate(
            &db,
            &manager,
            "read",
            "lecturer",
            Some(&lecturer),
            None,
            &empty,
        )
        .await?;
        let renamed = delegate(
            &db,
            &manager,
            "update",
            "lecturer",
            Some(&lecturer),
            Some(str_field(&initial_lecturer, "revision")),
            &json!({ "display_name": "Fictional lecturer" }),
        )
        .await?;
        assert_eq!(renamed["values"]["display_name"], "Fictional lecturer");
        assert_rejects_with(
            delegate(
                &db,
                &manager,
                "archive",
                "lecturer",
                Some(&lecturer),
                Some(str_field(&renamed, "revision")),
                &empty,
            )
            .await,
            "22023",
        );

        let template = delegate(
            &db,
            &manager,
            "create",
            "course_template",
            None,
            None,
            &json!({
                "title": "Fictional reviewed template",
                "owner_organisation_id": company_id,
                "exam_required": true,
            }),
        )
        .await?;
        let template_id = str_field(&template, "id");
        let sessions = json!([
            {
                "starts_at": "2042-06-07T09:00:00+10:00",
                "ends_at": "2042-06-07T12:00:00+10:00",
            }
        ]);
        let course = delegate(
            &db,
            &manager,
            "create",
            "course_run",
            None,
            None,
            &json!({
                "template_id": template_id,
                "organisation_id": company_id,
                "time_zone": "Australia/Brisbane",
                "sessions": sessions,
                "exam_required": false,
            }),
        )
        .await?;
        assert_eq!(course["values"]["exam_required"], false);
        assert_eq!(course["values"]["published"], false);
        assert_eq!(
            to_utc_iso_millis(
                course["values"]["sessions"][0]["starts_at"]
                    .as_str()
                    .expect("starts_at")
            )?,
            "2042-06-06T23:00:00.000Z"
        );
        let archived_course = delegate(
            &db,
            &manager,
            "archive",
            "course_run",
            Some(str_field(&course, "id")),
            Some(str_field(&course, "revision")),
            &empty,
        )
        .await?;
        assert_eq!(archived_course["values"]["archived"], true);
        let current_template = delegate(
            &db,
            &manager,
            "read",
            "course_template",
            Some(template_id),
            None,
            &empty,
        )
        .await?;
        let archived_template = delegate(
            &db,
            &manager,
            "archive",
            "course_template",
            Some(template_id),
            Some(str_field(&current_template, "revision")),
            &empty,
        )
        .await?;
        assert_eq!(archived_template["values"]["archived"], true);
        assert_rejects_with(
            delegate(
                &db,
                &manager,
                "create",
                "course_run",
                None,
                None,
                &json!({
                    "template_id": template_id,
                    "sessions": sessions,
                }),
            )
            .await,
            "22023",
        );

        let offer_package = json!({
            "format": "luminovia.course",
            "version": 1,
            "course": { "title": "Fictional platform order" },
            "run": {
                "time_zone": "Australia/Brisbane",
                "delivery_type": "online",
                "sessions": sessions,
            },
            "offer": {
                "linked_course": false,
                "audience": "marketplace",
                "terms": "Fictional assignment terms",
                "pricing": {
                    "basis": "net",
                    "amount": 350,
                    "total_amount": 350,
                    "currency": "EUR",
                    "rate_unit": "fixed_total",
                },
            },
        });
        let offer = delegate(
            &db,
            &admin,
            "create",
            "job",
            None,
            None,
            &json!({
                "organisation_id": company_id,
                "package": offer_package,
            }),
        )
        .await?;
        let offer_rev = str_field(&offer, "revision");
        assert!(
            offer_rev.starts_with(|c: char| ('1'..='9').contains(&c))
                && offer_rev.bytes().all(|b| b.is_ascii_digit()),
            "expected positive integer string revision, got {offer_rev:?}"
        );
        assert_eq!(offer["values"]["status"], "draft");

        let offer_id = str_field(&offer, "id");
        let edited = delegate(
            &db,
            &admin,
            "update",
            "job",
            Some(offer_id),
            Some(offer_rev),
            &json!({
                "description": "Updated platform order description",
                "reason": "Fictional scheduling team review",
            }),
        )
        .await?;
        assert_eq!(
            edited["values"]["description"],
            "Updated platform order description"
        );
        assert_rejects_with(
            delegate(
                &db,
                &admin,
                "archive",
                "job",
                Some(offer_id),
                Some(offer_rev),
                &empty,
            )
            .await,
            "PT409",
        );
        let archived_offer = delegate(
            &db,
            &admin,
            "archive",
            "job",
            Some(offer_id),
            Some(str_field(&edited, "revision")),
            &json!({ "reason": "Fictional training order retired" }),
        )
        .await?;
        assert_eq!(archived_offer["values"]["status"], "archived");

        let linked_template = delegate(
            &db,
            &admin,
            "create",
            "course_template",
            None,
            None,
            &json!({
                "title": "Fictional template for existing-run offer",
                "owner_organisation_id": company_id,
            }),
        )
        .await?;
        let linked_template_id = str_field(&linked_template, "id");
        let linked_run = delegate(
            &db,
            &admin,
            "create",
            "course_run",
            None,
            None,
            &json!({
                "template_id": linked_template_id,
                "organisation_id": company_id,
                "time_zone": "Australia/Brisbane",
                "sessions": sessions,
            }),
        )
        .await?;
        let linked_run_id = str_field(&linked_run, "id");
        let linked_offer = json!({
            "organisation_id": company_id,
            "run_id": linked_run_id,
            "run_revision": str_field(&linked_run, "revision"),
            "offer": {
                "linked_course": true,
                "audience": "marketplace",
                "terms": "Fictional terms for an existing course",
                "pricing": {
                    "basis": "gross",
                    "amount": 600,
                    "total_amount": 600,
                    "currency": "EUR",
                    "rate_unit": "fixed_total",
                    "platform_percent": 50,
                },
            },
        });
        delegate(
            &db,
            &admin,
            "update",
            "course_template",
            Some(linked_template_id),
            Some(str_field(&linked_template, "revision")),
            &json!({ "title": "Revised source course title" }),
        )
        .await?;
        assert_rejects_with(
            delegate(&db, &admin, "create", "job", None, None, &linked_offer).await,
            "PT409",
        );

        let reviewed_run = delegate(
            &db,
            &admin,
            "read",
            "course_run",
            Some(linked_run_id),
            None,
            &empty,
        )
        .await?;
        let mut reviewed_offer = linked_offer.clone();
        reviewed_offer["run_revision"] = reviewed_run["revision"].clone();

        let mut with_package = reviewed_offer.clone();
        with_package["package"] = offer_package;
        assert_rejects_with(
            delegate(&db, &admin, "create", "job", None, None, &with_package).await,
            "22023",
        );

        let mut wrong_org = reviewed_offer.clone();
        wrong_org["organisation_id"] = json!(random_uuid());
        assert_rejects_with(
            delegate(&db, &admin, "create", "job", None, None, &wrong_org).await,
            "42501",
        );

        let created_linked_offer =
            delegate(&db, &admin, "create", "job", None, None, &reviewed_offer).await?;
        assert_eq!(
            created_linked_offer["values"]["title"],
            "Revised source course title"
        );
        assert_eq!(
            db.sql(&format!(
                "select course_run_id from public.jobs where id={}",
                q(str_field(&created_linked_offer, "id")),
            ))
            .await?,
            linked_run_id
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.course_runs where template_id={}",
                q(linked_template_id),
            ))
            .await?,
            "1"
        );
        assert_eq!(
            created_linked_offer["values"]["sessions"],
            reviewed_run["values"]["sessions"]
        );

        assert_eq!(
            db.sql(
                "select has_function_privilege('authenticated','private.platform_json_catalogue(text,text,uuid,text,jsonb,uuid)','execute')"
            )
            .await?,
            "f"
        );

        Ok(())
    })
    .await
    .expect("db_platform_json_catalogue failed");
}
