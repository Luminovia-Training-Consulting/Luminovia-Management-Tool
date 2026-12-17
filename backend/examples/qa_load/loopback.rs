//! Synthetic HTTP boundary. No Docker or Supabase credentials are used.
use super::{Target, passed, run_owned, uuid};
use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::State,
    http::{HeaderMap, Method, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

#[derive(Default)]
struct Log {
    users: HashMap<String, String>,
    events: HashMap<String, Value>,
    files: HashMap<String, Bytes>,
    documents: Vec<Value>,
    versions: Vec<Value>,
    reject_login: bool,
    corrupt: bool,
    removed: usize,
    storage_deletes: usize,
}

async fn gateway(
    State(state): State<Arc<Mutex<Log>>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let actor = headers["authorization"]
        .to_str()
        .unwrap()
        .strip_prefix("Bearer ")
        .unwrap();
    let path = uri.path();
    if path == "/functions/v1/files"
        && headers["content-type"]
            .to_str()
            .unwrap()
            .starts_with("multipart/")
    {
        let boundary = multer::parse_boundary(headers["content-type"].to_str().unwrap()).unwrap();
        let mut form = multer::Multipart::new(Body::from(body).into_data_stream(), boundary);
        let file = form.next_field().await.unwrap().unwrap();
        assert_eq!(file.name(), Some("file"));
        let bytes = file.bytes().await.unwrap();
        assert_eq!(bytes.len(), 512 * 1024);
        let (id, version) = (uuid().unwrap(), uuid().unwrap());
        let mut log = state.lock().unwrap();
        log.files.insert(id.clone(), bytes);
        log.documents.push(json!({"id":id,"owner_id":actor}));
        log.versions.push(
            json!({"id":version,"document_id":id,"object_path":format!("{actor}/{id}/{version}")}),
        );
        return Json(json!({"document":{"id":id,"current_version_id":version,"owner_id":actor,"status":"clean"}})).into_response();
    }
    let payload: Value = serde_json::from_slice(&body).unwrap_or_default();
    let mut log = state.lock().unwrap();
    let value = match (method.as_str(), path) {
        ("POST", "/auth/v1/admin/users") => {
            let id = uuid().unwrap();
            log.users
                .insert(payload["email"].as_str().unwrap().into(), id.clone());
            json!({"id":id})
        }
        ("POST", "/auth/v1/token") => {
            if log.reject_login {
                return StatusCode::UNAUTHORIZED.into_response();
            }
            let id = &log.users[payload["email"].as_str().unwrap()];
            json!({"access_token":id,"user":{"id":id}})
        }
        ("POST", "/rest/v1/personal_events") => {
            for event in payload.as_array().unwrap() {
                log.events.insert(
                    event["user_id"].as_str().unwrap().into(),
                    event["id"].clone(),
                );
            }
            Value::Null
        }
        ("GET", "/rest/v1/personal_events") => json!([{"id":log.events[actor]}]),
        ("GET", "/auth/v1/user") => {
            assert_eq!(headers["origin"], "http://127.0.0.1:5273");
            assert_eq!(headers["apikey"], "anon");
            json!({"id":actor})
        }
        ("POST", "/rest/v1/rpc/job_discovery") => json!({"items":[{}]}),
        ("POST", "/functions/v1/files") => {
            assert_eq!(payload["action"], "download");
            assert!(
                log.versions
                    .iter()
                    .any(|v| v["id"] == payload["version_id"] && v["document_id"] == payload["id"])
            );
            if log.corrupt {
                return vec![0u8; 512 * 1024].into_response();
            }
            return log.files[payload["id"].as_str().unwrap()]
                .clone()
                .into_response();
        }
        ("GET", "/rest/v1/documents" | "/rest/v1/document_versions") => {
            let rows = if path.ends_with("/documents") {
                &log.documents
            } else {
                &log.versions
            };
            let range = if rows.is_empty() {
                "*/0".into()
            } else {
                format!("0-{}/{}", rows.len() - 1, rows.len())
            };
            return ([("content-range", range)], Json(rows)).into_response();
        }
        ("DELETE", p) if p.starts_with("/storage/v1/object/") => {
            assert_eq!(payload["prefixes"].as_array().unwrap().len(), 6);
            log.storage_deletes += 1;
            Value::Null
        }
        ("DELETE", p) if p.starts_with("/auth/v1/admin/users/") => {
            let id = p.rsplit('/').next().unwrap();
            assert!(log.users.values().any(|s| s == id));
            log.users.retain(|_, s| s != id);
            log.removed += 1;
            Value::Null
        }
        ("DELETE" | "PATCH", p) if p.starts_with("/rest/v1/") => Value::Null,
        ("POST", "/rest/v1/user_roles" | "/auth/v1/logout") => Value::Null,
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    Json(value).into_response()
}

#[tokio::test]
async fn bursts_check_real_multipart_download_hashes_and_cleanup_after_failed_login() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut target = Target {
        base: format!("http://{}", listener.local_addr().unwrap())
            .parse()
            .unwrap(),
        anon: "anon".into(),
        service: "service".into(),
        password: "fictional".into(),
        sessions: 15,
    };
    let log = Arc::new(Mutex::new(Log::default()));
    let app = Router::new().fallback(gateway).with_state(log.clone());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    for sessions in [15, 25] {
        target.sessions = sessions;
        let report = run_owned(&target).await.unwrap();
        assert!(passed(&report), "{report}");
        assert_eq!(report["marketplaceRows"], sessions * 3);
        assert_eq!(
            report["operations"]["file_download"]["bytes"],
            6 * 512 * 1024
        );
        let mut state = log.lock().unwrap();
        assert!(state.users.is_empty());
        assert_eq!(state.removed, sessions);
        assert_eq!(state.storage_deletes, 2);
        *state = Log::default();
    }
    log.lock().unwrap().corrupt = true;
    let report = run_owned(&target).await.unwrap();
    assert!(!passed(&report));
    assert_eq!(
        report["operations"]["file_download"]["failures"]["response_check_failed"],
        6
    );
    assert_eq!(report["operations"]["file_download"]["bytes"], 0);
    *log.lock().unwrap() = Log {
        reject_login: true,
        ..Default::default()
    };
    assert!(run_owned(&target).await.is_err());
    assert_eq!(log.lock().unwrap().removed, 1);
    // A foreign document injected into the response must stop deletion.
    log.lock()
        .unwrap()
        .documents
        .push(json!({"id":uuid().unwrap(),"owner_id":uuid().unwrap()}));
    assert!(matches!(
        run_owned(&target).await,
        Err("QA cleanup returned a document outside fixture ownership")
    ));
    assert_eq!(log.lock().unwrap().removed, 1);
    server.abort();
}
