//! Test only the process boundary with synthetic Docker identities. The actual
//! controller code performs all filesystem operations in a private directory.
use super::{mounts::MOUNTS, *};
use serde_json::json;
use services::{BACKEND, WEB};
use std::{cell::RefCell, fs};

struct Host {
    root: PathBuf,
    paused: bool,
    offline: bool,
    web_off: bool,
    fault: &'static str,
}
tokio::task_local! {static HOST:RefCell<Host>;}

fn source(root: &Path, project: &str, kind: &str, value: &str) -> PathBuf {
    if kind == "bind" {
        root.join(value)
    } else {
        root.join(format!("docker/volumes/{project}_{value}/_data"))
    }
}

fn identify(name: &str) -> (&'static str, &'static str, String) {
    for (n, service) in [
        "auth",
        "rest",
        "realtime",
        "storage",
        "api-gw",
        "functions",
        "db",
        "mailpit",
        "web",
    ]
    .into_iter()
    .enumerate()
    {
        let project = if service == "web" { WEB } else { BACKEND };
        let id = format!("{:064x}", n + 1);
        if name == format!("{project}-{service}-1") || id == name {
            return (project, service, id);
        }
    }
    panic!("unexpected service")
}

pub(in crate::maintenance) fn reply(args: &[&str]) -> Option<Outcome<String>> {
    HOST.try_with(|cell|{
        let mut host=cell.borrow_mut();
        let mut result=String::new();
        match args{
            ["ps",..]=>if host.fault=="orphan"{result="orphan".into();},
            ["info",..]=>result=host.root.join("docker").to_str().unwrap().into(),
            ["inspect","--type=container","--format",fields,name]=>{
                let (project,service,id)=identify(name);
                if fields.contains(".Mounts"){
                    let mounts:Vec<_>=MOUNTS.iter().filter(|m|m.2==service).map(|&(_,_,_,destination,kind,value)|{
                        json!({"Source":source(&host.root,project,kind,value),"Type":kind,"Destination":destination,"Name":format!("{project}_{value}")})
                    }).collect();
                    result=json!({"project":project,"service":service,"mounts":mounts}).to_string();
                }else{
                    let running=match service{"db"|"mailpit"=>!host.offline,"web"=>!host.web_off,_=>host.fault=="writer"};
                    result=json!({"id":id,"project":project,"service":service,"running":running,"paused":service=="web"&&host.paused,"health":"healthy"}).to_string();
                }
            }
            ["volume","inspect",_,_,volume]=>{
                let (project,value)=volume.split_once('_').unwrap();
                result=json!({"project":if host.fault=="owner"{"foreign"}else{project},"volume":value}).to_string();
            }
            ["pause",web]=>{assert_eq!(identify(web).1,"web");host.paused=true;}
            ["unpause",web]=>{assert_eq!(identify(web).1,"web");host.paused=false;}
            ["stop","--time","120",db,mail]=>{
                assert!(host.paused);
                assert_eq!((identify(db).1,identify(mail).1),("db","mailpit"));
                host.offline=true;
                if host.fault=="stop"{return Err("stop failed");}
            }
            ["start",_]=>host.offline=false,
            _=>panic!("unexpected command")
        }
        Ok(result)
    }).ok()
}

#[tokio::test]
async fn controller_rehearses_both_profiles_and_resumes_after_partial_stop() {
    for (no_edge, fault) in [
        (true, ""),
        (false, ""),
        (true, "release"),
        (false, "release"),
        (true, "owner"),
        (true, "writer"),
        (true, "stop"),
        (true, "orphan"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for path in [
            "www",
            "private",
            "private/updates",
            "private/update-backups",
            "private/update-backups/current",
        ] {
            files::create(&root.join(path)).unwrap();
        }
        let backup = root.join("private/update-backups/current");
        files::save(
            &backup.join("manifest.json"),
            &json!({"status":"complete","createdAt":jiff::Timestamp::now().to_string()}),
        )
        .unwrap();
        files::save(
            &root.join("private/updates/state.json"),
            &json!({"checkpointOwner":"runtime-checkpoint-v2","lastBackup":backup}),
        )
        .unwrap();
        fs::write(root.join("www/maintenance.enabled"), b"fenced").unwrap();
        for &(_, project, _, _, kind, value) in MOUNTS {
            let path = source(root, project, kind, value);
            fs::create_dir_all(&path).unwrap();
            fs::write(path.join("item"), b"preserve").unwrap();
        }
        let state = Host {
            root: root.into(),
            paused: false,
            offline: false,
            web_off: false,
            fault,
        };
        HOST.scope(RefCell::new(state), async {
            let source = backup_source(root, no_edge).await;
            if matches!(fault, "owner" | "writer" | "orphan") {
                assert!(source.is_err());
            } else {
                assert_eq!(source.unwrap().1, identify("luminovia-supabase-db-1").2);
            }
            let request = |action, id| Request {
                backup: backup.clone(),
                action,
                no_edge,
                public_unblocked: false,
                id,
            };
            let result = run(root, request(Action::Capture, None)).await;
            HOST.with(|s| assert!(!s.borrow().offline && !s.borrow().paused));
            if !fault.is_empty() && fault != "release" {
                assert!(result.is_err());
                return;
            }
            let record = result.unwrap();
            assert_eq!(record.mounts.len(), if no_edge { 6 } else { 7 });
            assert!(released_checkpoint(&backup).is_err());
            if fault == "release" {
                run(root, request(Action::Release, Some(record.id.clone())))
                    .await
                    .unwrap();
                released_checkpoint(&backup).unwrap();
                fs::write(backup.join("rollback-state/unknown"), b"preserve").unwrap();
                assert!(released_checkpoint(&backup).is_err());
                return;
            }
            fs::write(root.join("data/postgres/item"), b"candidate").unwrap();
            let restore = || request(Action::Restore, Some(record.id.clone()));
            assert!(run(root, restore()).await.is_err());
            HOST.with(|s| {
                s.borrow_mut().offline = true;
                s.borrow_mut().web_off = true;
            });
            let pending = run(root, restore()).await.unwrap();
            assert_eq!(pending.status, Status::DataRestoredPendingHealth);
            assert!(released_checkpoint(&backup).is_err());
            assert_eq!(
                fs::read(root.join("data/postgres/item")).unwrap(),
                b"preserve"
            );
            assert!(run(root, restore()).await.is_err());
        })
        .await;
    }
}
