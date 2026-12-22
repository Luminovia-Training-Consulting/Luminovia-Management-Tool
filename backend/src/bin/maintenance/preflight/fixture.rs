//! Test-only Docker boundary. Use real filesystem and copy operations, no daemon.
use serde_json::json;
use std::{cell::RefCell, path::PathBuf};
type Result<T> = std::result::Result<T, &'static str>;
pub(super) struct State {
    pub root: PathBuf,
    pub fault: &'static str,
    pub log: Vec<String>,
    pub stopped: bool,
    pub candidate: String,
}
tokio::task_local! {pub(super) static STATE:RefCell<State>;}
pub(in crate::maintenance) async fn docker(
    args: &[&str],
    _: Option<&str>,
    _: u64,
) -> Result<String> {
    if let Some(result) = crate::maintenance::checkpoint::fixture::reply(args) {
        return result;
    }
    STATE.with(|slot|{
    let mut s=slot.borrow_mut();
    let original="a".repeat(64);
    let clone="b".repeat(64);
    let source=s.root.join("data/postgres");
    let config=s.root.join("config");
    s.log.push(args[0].to_owned());
    let Some(&last) = args.last() else {
        panic!("empty docker args");
    };
    match args{
        ["ps","--all","--quiet",..]=>Ok(if s.fault=="orphan"{"old"}else{""}.into()),
        ["inspect","--type=container","--format",fields,name] if fields.contains(".State.Running")=>{
            let Some(service) = name.strip_prefix("luminovia-supabase-").and_then(|rest| rest.strip_suffix("-1")) else {
                panic!("unexpected container name {name}");
            };
            Ok(json!({"project":"luminovia-supabase","service":service,"id":"d".repeat(64),"running":false,"paused":false,"health":null}).to_string())
        }
        ["inspect","--type=container",..] if last=="luminovia-supabase-db-1" =>Ok(json!({
            "project":"luminovia-supabase","service":"db","id":original,
            "health":if s.stopped{"starting"}else{"healthy"},
            "mounts":[{"Destination":"/var/lib/postgresql/data","Source":source},{"Destination":"/etc/postgresql-custom","Source":config}]
        }).to_string()),
        ["stop",..]=>{assert_eq!(last,original);s.stopped=true;if s.fault=="copy"{std::fs::remove_dir(&config).map_err(|_| "copy fault")?;}Ok(String::new())}
        ["inspect","--format","{{.State.Status}}",_]=>{assert!(s.stopped);Ok("exited".into())}
        ["start",_] if last==original=>{s.stopped=false;Ok(String::new())}
        ["create","--name",name,"--label",label,..]=>{
            assert!(!s.stopped);
            assert_eq!(label,&format!("org.luminovia.postgres-preflight={name}"));
            assert!(args.windows(2).any(|p|p==["--network","none"]));
            let Some(env_pos) = args.iter().position(|v|*v=="--env-file") else {
                panic!("missing --env-file");
            };
            let env=args[env_pos+1];
            let Some(dir) = std::path::Path::new(env).parent() else {
                panic!("missing env parent");
            };
            assert_eq!(std::fs::read(dir.join("data/PG_VERSION")).map_err(|_| "pg version")?,b"17");
            assert!(dir.join("config").is_dir());
            assert!(dir.starts_with(s.root.join("private/postgres-preflight")));
            let source_str = source.to_string_lossy();
            assert!(!args.iter().any(|arg|arg.contains("fixture-password")||arg.contains(source_str.as_ref())));
            s.candidate=name.to_string();
            if s.fault=="create"{return Err("docker timeout");}
            Ok(clone)
        }
        ["inspect","--type=container",..] if last==s.candidate=>Ok(format!("{clone} {}",if s.fault=="owner"{"foreign"}else{last})),
        ["start",id] if *id==clone=>Ok(String::new()),
        ["exec",id,"pg_isready",..] if *id==clone=>Ok(String::new()),
        ["ps","--all",..]=>Ok(clone),
        ["rm","--force","--volumes",id] if *id==clone=>Ok(String::new()),
        _=>panic!("unexpected Docker operation {}",args[0])
    }
 })
}
pub(super) fn query(id: &str, db: &str, key: &str) -> Option<Result<String>> {
    STATE
        .try_with(|slot| {
            let s = slot.borrow();
            assert_eq!(db, "postgres");
            assert!(!s.stopped);
            let candidate = id == "b".repeat(64);
            Ok(match key {
                "version" => "170012",
                "databases" if candidate && s.fault == "inventory" => r#"{"name":"new"}"#,
                "databases" => r#"{"name":"postgres"}"#,
                "fingerprint" if candidate && s.fault == "data" => "changed",
                "fingerprint" => "original",
                "collations" if s.fault == "collation" => r#"{"stored":"1","actual":"2"}"#,
                "collations" | "database_collations" => "",
                _ => panic!("unrecognized probe"),
            }
            .into())
        })
        .ok()
}
