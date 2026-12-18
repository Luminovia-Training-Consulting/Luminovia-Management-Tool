//! Ported from `scripts/calendar-color-db-tests.mjs`.
//! Isolated PostgreSQL checks for actor-private palette reads, writes and optimistic versions.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::assert_lms_response;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

#[derive(Clone, Copy)]
enum RpcArg<'a> {
    Int(i64),
    Str(&'a str),
}

impl RpcArg<'_> {
    fn to_sql(self) -> String {
        match self {
            Self::Int(value) => value.to_string(),
            Self::Str(value) => q(value),
        }
    }
}

async fn rpc(
    db: &TestDatabase,
    who: &str,
    name: &str,
    args: &[RpcArg<'_>],
) -> Result<Value, QaError> {
    let formatted_args = args
        .iter()
        .map(|value| value.to_sql())
        .collect::<Vec<_>>()
        .join(",");
    db.actor_json(who, &format!("select public.{name}({formatted_args})"))
        .await
}

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

#[tokio::test]
async fn db_calendar_color() {
    if !qa::require_portal_test_mode("db_calendar_color") {
        return;
    }

    with_default_test_database("calendar_colors_test", |db| async move {
        let first = random_uuid();
        let second = random_uuid();
        let admin = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id,email) values('{first}','color-first@example.invalid'),('{second}','color-second@example.invalid'),('{admin}','color-admin@example.invalid');insert into public.user_roles(user_id,role) values('{first}','lecturer'),('{second}','lecturer'),('{admin}','admin');",
        ))
        .await?;

        let personal = "#E6E0F0";
        let assigned = "#DCE9F8";
        let customer = "#F5DDE7";
        let mut checks = 0_usize;

        // Color defaults are per actor and saving is versioned with a fixed light palette
        let first_defaults = rpc(&db, &first, "get_my_calendar_color_preferences", &[]).await?;
        assert_lms_response("get_my_calendar_color_preferences", &first_defaults)?;
        assert_eq!(
            first_defaults,
            json!({
                "personal_event_color": "#DCE9F8",
                "assignment_event_color": "#DCE9F8",
                "customer_event_color": "#DCE9F8",
                "version": 0,
            })
        );

        let saved = rpc(
            &db,
            &first,
            "save_my_calendar_color_preferences",
            &[
                RpcArg::Int(0),
                RpcArg::Str(personal),
                RpcArg::Str(assigned),
                RpcArg::Str(customer),
            ],
        )
        .await?;
        assert_lms_response("save_my_calendar_color_preferences", &saved)?;
        assert_eq!(
            saved,
            json!({
                "personal_event_color": personal,
                "assignment_event_color": assigned,
                "customer_event_color": customer,
                "version": 1,
            })
        );
        assert_eq!(
            rpc(&db, &first, "get_my_calendar_color_preferences", &[]).await?,
            saved
        );
        assert_eq!(
            rpc(&db, &second, "get_my_calendar_color_preferences", &[]).await?,
            json!({
                "personal_event_color": "#DCE9F8",
                "assignment_event_color": "#DCE9F8",
                "customer_event_color": "#DCE9F8",
                "version": 0,
            })
        );
        assert_eq!(
            rpc(&db, &admin, "get_my_calendar_color_preferences", &[]).await?,
            json!({
                "personal_event_color": "#DCE9F8",
                "assignment_event_color": "#DCE9F8",
                "customer_event_color": "#DCE9F8",
                "version": 0,
            })
        );

        assert_err_matches(
            rpc(
                &db,
                &first,
                "save_my_calendar_color_preferences",
                &[
                    RpcArg::Int(0),
                    RpcArg::Str(personal),
                    RpcArg::Str(assigned),
                    RpcArg::Str(customer),
                ],
            )
            .await,
            "PT409",
        );
        assert_err_matches(
            rpc(
                &db,
                &first,
                "save_my_calendar_color_preferences",
                &[
                    RpcArg::Int(1),
                    RpcArg::Str("#000000"),
                    RpcArg::Str(assigned),
                    RpcArg::Str(customer),
                ],
            )
            .await,
            "22023",
        );
        assert_err_matches(
            db.actor(
                &second,
                &format!("select * from private.calendar_color_preferences where user_id='{first}'"),
            )
            .await,
            "permission denied",
        );
        assert_err_matches(
            db.actor(
                &admin,
                &format!(
                    "update private.calendar_color_preferences set personal_event_color='{customer}' where user_id='{first}'"
                ),
            )
            .await,
            "permission denied",
        );

        let stored = db
            .sql(&format!(
                "select count(*) from private.calendar_color_preferences where user_id='{first}'"
            ))
            .await?;
        assert_eq!(stored, "1");

        checks += 1;
        println!("PASS Color defaults are per actor and saving is versioned with a fixed light palette");
        println!("PASS: {checks} isolated calendar color preference DB groups.");
        Ok(())
    })
    .await
    .expect("db_calendar_color failed");
}
