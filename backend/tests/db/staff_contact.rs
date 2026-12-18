//! Ported from `scripts/staff-contact-db-tests.mjs`.
//! Real SQL consent, current identity and role boundaries for staff contacts.

use serde_json::json;

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::util::random_uuid;

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pat: &str) {
    let err = res.expect_err(&format!("expected error matching {pat}"));
    assert!(err.matches(pat), "expected {pat}, got {err}");
}

#[tokio::test]
async fn db_staff_contact() {
    if !qa::require_portal_test_mode("db_staff_contact") {
        return;
    }

    with_default_test_database("staff_contact", |db| async move {
        let owner = random_uuid();
        let peer = random_uuid();
        let admin = random_uuid();
        let participant = random_uuid();
        let client = random_uuid();

        let rpc = |who: &str, name: &str, args: Vec<String>| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!("select public.{name}({})", args.join(","));
            async move { db.actor_json(&who, &stmt).await }
        };

        let user_values = [&owner, &peer, &admin, &participant, &client]
            .iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email) values {user_values};
  insert into public.user_roles(user_id,role) values({},'lecturer'),({},'senior_lecturer'),({},'admin'),({},'participant'),({},'client');
  update public.profiles set phone='+49 40 123456' where id={};",
            q(&owner),
            q(&peer),
            q(&admin),
            q(&participant),
            q(&client),
            q(&owner),
        ))
        .await?;

        let mut checks = 0_usize;

        // Check 1: Directory contact defaults remain private even for administrators
        {
            for who in [&owner, &peer, &admin, &client] {
                assert_eq!(
                    rpc(who, "person_contact", vec![q(&owner)]).await?,
                    json!({ "email": null, "phone": null })
                );
            }
            assert_err_matches(
                rpc(&participant, "person_contact", vec![q(&owner)]).await,
                "Active account required",
            );
            let own = rpc(&owner, "contact_visibility_preferences", vec![]).await?;
            assert_eq!(own["email_visible"], json!(false));
            assert_eq!(own["phone_visible"], json!(false));
            assert_eq!(own["version"], json!(0));
            assert_eq!(own["email_address"], json!(format!("{owner}@example.invalid")));
            assert_err_matches(
                db.actor_with_aal(
                    &admin,
                    "aal1",
                    "select * from private.staff_contact_visibility",
                )
                .await,
                "permission denied",
            );
            assert_eq!(
                db.sql(
                    "select has_function_privilege('anon','public.person_contact(uuid)','execute')",
                )
                .await?,
                "f"
            );
            checks += 1;
            println!("PASS Directory contact defaults remain private even for administrators");
        }

        let payload = json!({ "email_visible": true, "phone_visible": false });

        // Check 2: Self opt-in reveals exactly selected current contacts to active staff
        {
            rpc(
                &owner,
                "save_contact_visibility_preferences",
                vec![q(&payload.to_string()), "0".to_owned()],
            )
            .await?;
            for who in [&peer, &admin] {
                assert_eq!(
                    rpc(who, "person_contact", vec![q(&owner)]).await?,
                    json!({ "email": format!("{owner}@example.invalid"), "phone": null })
                );
            }
            assert_eq!(
                rpc(&client, "person_contact", vec![q(&owner)]).await?,
                json!({ "email": null, "phone": null })
            );
            assert_err_matches(
                rpc(&participant, "person_contact", vec![q(&owner)]).await,
                "Active account required",
            );
            assert_eq!(
                rpc(&peer, "contact_visibility_preferences", vec![]).await?["email_visible"],
                json!(false)
            );
            checks += 1;
            println!("PASS Self opt-in reveals exactly selected current contacts to active staff");
        }

        // Check 3: Forged identity, extra fields and stale versions cannot edit another account
        {
            for bad in [
                json!({ "email_visible": true, "phone_visible": false, "user_id": peer }),
                json!({
                    "email_visible": true,
                    "phone_visible": false,
                    "email_address": "forged@example.invalid",
                }),
                json!({ "email_visible": "true", "phone_visible": false }),
            ] {
                assert_err_matches(
                    rpc(
                        &owner,
                        "save_contact_visibility_preferences",
                        vec![q(&bad.to_string()), "1".to_owned()],
                    )
                    .await,
                    "22023",
                );
            }
            assert_err_matches(
                rpc(
                    &owner,
                    "save_contact_visibility_preferences",
                    vec![q(&payload.to_string()), "0".to_owned()],
                )
                .await,
                "PT409",
            );
            assert_eq!(
                rpc(&owner, "contact_visibility_preferences", vec![]).await?["version"],
                json!(1)
            );
            checks += 1;
            println!("PASS Forged identity, extra fields and stale versions cannot edit another account");
        }

        // Check 4: Real simultaneous consent writes serialize with one CAS winner
        {
            let first_write = json!({ "email_visible": false, "phone_visible": true });
            let second_write = json!({ "email_visible": true, "phone_visible": true });
            let (r1, r2) = tokio::join!(
                rpc(
                    &owner,
                    "save_contact_visibility_preferences",
                    vec![q(&first_write.to_string()), "1".to_owned()],
                ),
                rpc(
                    &owner,
                    "save_contact_visibility_preferences",
                    vec![q(&second_write.to_string()), "1".to_owned()],
                ),
            );
            let results = [r1, r2];
            assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
            let rejected = results
                .iter()
                .find_map(|r| r.as_ref().err())
                .ok_or_else(|| QaError::new("expected one CAS rejection"))?;
            assert!(rejected.matches("PT409"), "expected PT409, got {rejected}");
            rpc(
                &owner,
                "save_contact_visibility_preferences",
                vec![q(&second_write.to_string()), "2".to_owned()],
            )
            .await?;
            checks += 1;
            println!("PASS Real simultaneous consent writes serialize with one CAS winner");
        }

        // Check 5: Email and phone are read from current saved sources, never copied snapshots
        {
            db.sql(&format!(
                "update auth.users
                 set email='changed-contact@example.invalid'
                 where id = {};
                update public.profiles
                set phone='+61 7 12345678'
                where id = {};",
                q(&owner),
                q(&owner),
            ))
            .await?;
            assert_eq!(
                rpc(&peer, "person_contact", vec![q(&owner)]).await?,
                json!({
                    "email": "changed-contact@example.invalid",
                    "phone": "+61 7 12345678",
                })
            );
            let summary = rpc(&peer, "person_profile", vec![q(&owner)]).await?;
            let summary_obj = summary
                .as_object()
                .ok_or_else(|| QaError::new("expected person_profile object"))?;
            assert!(!summary_obj.contains_key("email"));
            assert!(!summary_obj.contains_key("phone"));
            let directory = rpc(&peer, "people_directory", vec![]).await?;
            let directory_json = serde_json::to_string(&directory)?;
            assert!(!directory_json.contains("changed-contact@example.invalid"));
            checks += 1;
            println!("PASS Email and phone are read from current saved sources, never copied snapshots");
        }

        // Check 6: Revoking sharing removes contacts immediately on next authorised read
        {
            let revoked = json!({ "email_visible": false, "phone_visible": false });
            let restored = json!({ "email_visible": true, "phone_visible": true });
            rpc(
                &owner,
                "save_contact_visibility_preferences",
                vec![q(&revoked.to_string()), "3".to_owned()],
            )
            .await?;
            assert_eq!(
                rpc(&admin, "person_contact", vec![q(&owner)]).await?,
                json!({ "email": null, "phone": null })
            );
            rpc(
                &owner,
                "save_contact_visibility_preferences",
                vec![q(&restored.to_string()), "4".to_owned()],
            )
            .await?;
            checks += 1;
            println!("PASS Revoking sharing removes contacts immediately on next authorised read");
        }

        // Check 7: Current staff role changes and target suspension override retained opt-in
        {
            db.sql(&format!(
                "delete\n                       from public.user_roles\n                       where user_id = {}",
                q(&peer),
            ))
            .await?;
            assert_err_matches(
                rpc(&peer, "person_contact", vec![q(&owner)]).await,
                "Active account required",
            );
            db.sql(&format!(
                "update public.profiles\n                       set active= false\n                       where id = {}",
                q(&owner),
            ))
            .await?;
            assert_eq!(
                rpc(&admin, "person_contact", vec![q(&owner)]).await?,
                json!({ "email": null, "phone": null })
            );
            assert_err_matches(
                rpc(&owner, "contact_visibility_preferences", vec![]).await,
                "42501",
            );
            assert_err_matches(
                rpc(&owner, "person_contact", vec![q(&peer)]).await,
                "42501",
            );
            checks += 1;
            println!("PASS Current staff role changes and target suspension override retained opt-in");
        }

        // Check 8: Pure participant and client cannot opt into staff sharing or forge roles
        {
            for who in [&participant, &client] {
                assert_err_matches(
                    rpc(
                        who,
                        "save_contact_visibility_preferences",
                        vec![q(&payload.to_string()), "0".to_owned()],
                    )
                    .await,
                    "42501",
                );
            }
            assert_err_matches(
                rpc(&participant, "contact_visibility_preferences", vec![]).await,
                "Active account required",
            );
            checks += 1;
            println!("PASS Pure participant and client cannot opt into staff sharing or forge roles");
        }

        println!("Passed {checks} staff contact PostgreSQL groups.");
        Ok(())
    })
    .await
    .expect("db_staff_contact failed");
}
