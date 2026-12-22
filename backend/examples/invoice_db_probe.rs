//! Test only. The disposable fixture supplies its own database and role.
//! Run all reads through one physical connection, including denied requests.
use luminovia_backend::{
    identifiers::UserId,
    invoice_repository::{Assurance, InvoiceRepository, InvoiceSession, ReadError},
};
use serde_json::Value;
use sqlx::postgres::PgConnectOptions;
use std::collections::HashMap;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let socket = args.next().ok_or("missing socket argument")?;
    let database = args.next().ok_or("missing database argument")?;
    let suffix = database
        .strip_prefix("lecturer_invoice_history_")
        .ok_or("unexpected database prefix")?;
    assert!(suffix.len() == 32 && suffix.bytes().all(|b| b.is_ascii_hexdigit()));
    let options = PgConnectOptions::new_without_pgpass()
        .socket(socket)
        .port(5432)
        .database(&database)
        .username(&format!("reader_{suffix}"));
    let reader = InvoiceRepository::connect(options, 1)
        .await
        .map_err(|e| format!("{e:?}"))?;
    let mut reports = Vec::new();
    let mut owned_reports = HashMap::new();
    for arg in args {
        let mut fields = arg.split(':');
        let scope = fields.next().ok_or("missing scope field")?;
        let user = fields.next().ok_or("missing user field")?;
        let session_id = fields.next().ok_or("missing session_id field")?;
        let assurance = match fields.next().ok_or("missing assurance field")? {
            "aal1" => Assurance::Aal1,
            "aal2" => Assurance::Aal2,
            _ => panic!("invalid assurance"),
        };
        assert!(fields.next().is_none());
        let actor = user.parse::<UserId>()?;
        assert!(matches!(scope, "own" | "own-check" | "all" | "deny"));
        let result = reader
            .overview(
                InvoiceSession {
                    actor,
                    session_id: session_id.into(),
                    assurance,
                },
                matches!(scope, "all" | "deny"),
            )
            .await;
        if scope == "deny" {
            assert_eq!(result, Err(ReadError::Denied));
            continue;
        }
        let report = serde_json::from_slice::<Value>(&result.map_err(|e| format!("{e:?}"))?)?;
        match scope {
            "own" => {
                owned_reports.insert(user.to_owned(), report.clone());
                reports.push(report);
            }
            "own-check" => assert_eq!(owned_reports.get(user), Some(&report)),
            "all" => reports.push(report),
            _ => unreachable!(),
        }
    }
    reader.close().await;
    println!("{}", serde_json::to_string(&reports)?);
    Ok(())
}
