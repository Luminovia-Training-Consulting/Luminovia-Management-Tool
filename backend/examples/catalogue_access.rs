//! Export effective grants from a local disposable replay. Never executes an
//! application routine. USAGE and EXECUTE are deliberately separate.
#[path = "catalogue_common/connection_dao.rs"]
mod connection_dao;
#[path = "catalogue_access/dao.rs"]
mod dao;
#[path = "catalogue_common/format.rs"]
mod format;
use serde_json::{Value, json};
use std::io::Write;
use std::path::Path;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const ROLES: [&str; 3] = ["anon", "authenticated", "service_role"];
const SCHEMAS: [&str; 2] = ["public", "private"];
const KINDS: [&str; 4] = ["f", "w", "a", "p"];
const LIMITS: [&str; 6] = [
    "Routine EXECUTE and containing-schema USAGE are reported separately; these checks do not by themselves establish that a routine is invocable.",
    "Privilege checks report privileges available to the named role, including applicable PUBLIC grants and privileges available through current role inheritance.",
    "Missing expected roles are emitted with role_exists false and NULL privilege and role-attribute results.",
    "login and bypassrls are raw attributes of the named role. No session role changes are evaluated.",
    "Privilege functions accept role and object OIDs internally; OIDs are not included in output.",
    "These catalogue results do not establish PostgREST routability, HTTP exposure, row-level security decisions, or authorization for a particular request.",
];
#[derive(Default)]
struct Catalogue {
    roles: [Option<(bool, bool)>; 3],
    schemas: Vec<(String, Grants)>,
    routines: Vec<(String, String, String, String, bool, Grants)>,
}
type Grants = [Option<bool>; 3];
impl Catalogue {
    fn report(mut self) -> Value {
        self.schemas.sort_unstable();
        self.routines.sort_unstable();
        let mut roles = vec![];
        let mut schemas = vec![];
        let mut routines = vec![];
        for (i, role) in ROLES.iter().enumerate() {
            let attrs = self.roles[i];
            let exists = attrs.is_some();
            roles.push(json!({"role":role,"exists":exists,"login":attrs.map(|a|a.0),"bypassrls":attrs.map(|a|a.1)}));
            for (schema, grants) in &self.schemas {
                schemas.push(
                    json!({"role":role,"schema":schema,"role_exists":exists,"usage":grants[i]}),
                );
            }
            for (schema, name, args, kind, definer, grants) in &self.routines {
                routines.push(
                    json!({"role":role,"schema":schema,"routine":name,"identity_arguments":args,
                  "kind":kind,"role_exists":exists,"execute":grants[i],"security_definer":definer}),
                );
            }
        }
        json!({"format_version":1,"scope":{"application_schemas":SCHEMAS,"expected_roles":ROLES,"routine_kinds":KINDS,"limits":LIMITS},
          "roles":roles,"schema_usage":schemas,"routine_execute":routines})
    }
}
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() != 2 || !Path::new(&args[0]).is_absolute() || args[1].is_empty() {
        return Err("usage: catalogue_access /absolute/socket/directory database".into());
    }
    let report = dao::scan(Path::new(&args[0]), &args[1]).await?.report();
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    format::write(&mut out, &report, 0)?;
    writeln!(out)?;
    out.flush()?;
    Ok(())
}
#[test]
fn absent_role_is_distinct_from_denied_and_overloads_are_sorted() {
    let grants = [None, Some(false), Some(true)];
    let report = Catalogue {
        roles: [None, Some((false, false)), Some((true, true))],
        schemas: vec![("public".into(), grants)],
        routines: ["z text", "a integer"]
            .map(|args| {
                (
                    "public".into(),
                    "f".into(),
                    args.into(),
                    "f".into(),
                    true,
                    grants,
                )
            })
            .into(),
    }
    .report();
    assert_eq!(report["roles"][0]["exists"], false);
    assert_eq!(
        report["routine_execute"][0]["identity_arguments"],
        "a integer"
    );
    assert_eq!(report["routine_execute"][0]["execute"], Value::Null);
    assert_eq!(report["routine_execute"][2]["execute"], false);
    assert_eq!(report["schema_usage"][2]["usage"], true);
}
