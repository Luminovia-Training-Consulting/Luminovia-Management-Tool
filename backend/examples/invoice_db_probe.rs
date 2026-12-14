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
async fn main() {
    let mut args = std::env::args().skip(1);
    let socket = args.next().unwrap();
    let database = args.next().unwrap();
    let suffix = database.strip_prefix("lecturer_invoice_history_").unwrap();
    assert!(suffix.len() == 32 && suffix.bytes().all(|b| b.is_ascii_hexdigit()));
    let options = PgConnectOptions::new_without_pgpass()
        .socket(socket)
        .port(5432)
        .database(&database)
        .username(&format!("reader_{suffix}"));
    let reader = InvoiceRepository::connect(options, 1).await.unwrap();
    let mut reports = Vec::new();
    let mut owned_reports = HashMap::new();
    for arg in args {
        let mut fields = arg.split(':');
        let scope = fields.next().unwrap();
        let user = fields.next().unwrap();
        let session_id = fields.next().unwrap();
        let assurance = match fields.next().unwrap() {
            "aal1" => Assurance::Aal1,
            "aal2" => Assurance::Aal2,
            _ => panic!("invalid assurance"),
        };
        assert!(fields.next().is_none());
        let actor = user.parse::<UserId>().unwrap();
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
        let report = serde_json::from_slice::<Value>(&result.unwrap()).unwrap();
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
    println!("{}", serde_json::to_string(&reports).unwrap());
}
