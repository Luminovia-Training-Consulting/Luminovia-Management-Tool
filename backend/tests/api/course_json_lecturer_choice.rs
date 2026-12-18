//! Ported from `scripts/course-json-lecturer-choice-api-check.mjs`.
//! Check the names-only JSON lecturer picker through real isolated Auth and REST.

use crate::qa::api::{checked, with_api_fixture};
use crate::qa::contracts::assert_lms_response;
use crate::qa::db::q;
use crate::qa::require_portal_test_mode;
use crate::qa::util::random_uuid;
use serde_json::{Value, json};
use std::sync::Arc;

#[tokio::test]
async fn api_course_json_lecturer_choice() {
    if !require_portal_test_mode("api_course_json_lecturer_choice") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let admin = fixture.actor("json-picker-admin", "admin").await?;
        let manager = fixture.actor("json-picker-management", "management").await?;
        let contact = fixture.actor("json-picker-client", "client").await?;
        let first = fixture.actor("json-picker-active", "lecturer").await?;
        let second = fixture
            .actor("json-picker-senior", "senior_lecturer")
            .await?;
        let suspended = fixture.actor("json-picker-suspended", "lecturer").await?;

        let company = random_uuid();
        let other = random_uuid();
        let display_name = format!("Fictional JSON picker {}", fixture.suffix);

        {
            let cleanup_fixture = Arc::clone(&fixture);
            let contact_id = contact.id.clone();
            let company_id = company.clone();
            let other_id = other.clone();
            fixture.defer(async move {
                cleanup_fixture
                    .sql(&format!(
                        "\n    delete from public.client_organisation_memberships where user_id={};\n    delete from public.organisations where id in ({},{});\n  ",
                        q(&contact_id),
                        q(&company_id),
                        q(&other_id),
                    ))
                    .await?;
                Ok(())
            });
        }

        let profile_ids = [&first.id, &second.id, &suspended.id, &contact.id]
            .into_iter()
            .map(|id| q(id))
            .collect::<Vec<_>>()
            .join(",");

        fixture
            .sql(&format!(
                "\n    insert into public.organisations(id,name) values\n      ({},'Fictional REST picker company'),({},'Fictional REST picker second company');\n    insert into public.client_organisation_memberships(user_id,organisation_id)\n      values ({},{});\n    update public.profiles set display_name={}\n      where id in ({});\n    update public.profiles set active=false where id={};\n    insert into private.company_lecturer_blocks(organisation_id,lecturer_id,blocked,version)\n      values ({},{},true,1);\n  ",
                q(&company),
                q(&other),
                q(&contact.id),
                q(&company),
                q(&display_name),
                profile_ids,
                q(&suspended.id),
                q(&other),
                q(&second.id),
            ))
            .await?;

        let name = "course_json_marketplace_lecturer_candidates";
        let params = json!({
            "p_organisation_ids": [&company],
            "p_search": fixture.suffix,
            "p_limit": 30,
        });

        let mut expected_ids = [first.id.clone(), second.id.clone()];
        expected_ids.sort();
        let expected: Vec<Value> = expected_ids
            .iter()
            .map(|id| json!({ "id": id, "display_name": display_name }))
            .collect();

        let results = checked(
            admin.client.rpc(name, params.clone()).await?,
            "Admin candidate lookup",
        )?;
        assert_lms_response(name, &results)?;
        assert_eq!(results, Value::Array(expected.clone()));

        let scoped = checked(
            manager
                .client
                .rpc(
                    name,
                    json!({
                        "p_organisation_ids": [&company, &other],
                        "p_search": fixture.suffix,
                        "p_limit": 30,
                    }),
                )
                .await?,
            "Manager scoped candidate lookup",
        )?;
        assert_eq!(
            scoped,
            json!([{ "id": first.id, "display_name": display_name }])
        );

        let limited = checked(
            admin
                .client
                .rpc(
                    name,
                    json!({
                        "p_organisation_ids": [&company],
                        "p_search": fixture.suffix,
                        "p_limit": 1,
                    }),
                )
                .await?,
            "Limited candidate lookup",
        )?;
        assert_eq!(limited, Value::Array(expected[..1].to_vec()));

        assert_eq!(
            admin
                .client
                .rpc(
                    name,
                    json!({
                        "p_organisation_ids": [&company],
                        "p_search": fixture.suffix,
                        "p_limit": 51,
                    }),
                )
                .await?
                .error_code(),
            Some("22023")
        );

        assert_eq!(
            admin
                .client
                .rpc_get(name, &[("p_search", &fixture.suffix)])
                .await?
                .error_code(),
            Some("PT405")
        );
        assert_eq!(
            contact.client.rpc(name, params.clone()).await?.error_code(),
            Some("42501")
        );
        assert_eq!(
            first.client.rpc(name, params.clone()).await?.error_code(),
            Some("42501")
        );
        assert_eq!(
            suspended
                .client
                .rpc(name, params.clone())
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            fixture.service.rpc(name, params).await?.error_code(),
            Some("42501")
        );

        println!(
            "PASS real Auth/REST marketplace JSON lecturer selection is bounded, scoped and names-only."
        );
        Ok(())
    })
    .await
    .expect("api_course_json_lecturer_choice failed");
}
