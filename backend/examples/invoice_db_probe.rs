//! Test only. The disposable fixture supplies its own database and role.
//! Run all reads through one physical connection, including denied requests.
use luminovia_backend::{
    identifiers::UserId,
    invoice_repository::{Assurance, InvoiceRepository, InvoiceSession, ReadError},
};
use serde_json::Value;
use sqlx::postgres::PgConnectOptions;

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
    for arg in args {
        let (scope, user) = arg.split_once(':').unwrap();
        let actor = user.parse::<UserId>().unwrap();
        assert!(matches!(scope, "own" | "all" | "deny"));
        let result = reader
            .overview(
                InvoiceSession {
                    actor,
                    session_id: "00000000-0000-4000-8000-000000000001".into(),
                    assurance: Assurance::Aal1,
                },
                scope != "own",
            )
            .await;
        if scope == "deny" {
            assert_eq!(result, Err(ReadError::Denied));
            continue;
        }
        reports.push(serde_json::from_slice::<Value>(&result.unwrap()).unwrap());
    }
    reader.close().await;
    println!("{}", serde_json::to_string(&reports).unwrap());
}
