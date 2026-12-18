use super::*;
use axum::{Router, extract::State, http::StatusCode, response::IntoResponse, routing::post};
use std::sync::{Arc, Mutex};
use tempfile::TempDir;
use tokio::net::TcpListener;

fn jwt(role: &str) -> String {
    let payload = URL_SAFE_NO_PAD.encode(json!({ "role": role }).to_string().as_bytes());
    format!("eyJhbGciOiJIUzI1NiJ9.{payload}.fictional")
}

type RpcCalls = Arc<Mutex<Vec<(String, Value)>>>;
type RpcHandler = Arc<dyn Fn(String, Value) -> (StatusCode, Value) + Send + Sync>;

async fn start_rpc_server(
    handler: impl Fn(String, Value) -> (StatusCode, Value) + Send + Sync + 'static,
) -> (String, RpcCalls) {
    let calls: RpcCalls = Arc::new(Mutex::new(Vec::new()));
    let calls_c = Arc::clone(&calls);
    let handler: RpcHandler = Arc::new(handler);
    let app = Router::new()
        .route(
            "/{*rest}",
            post(
                |State((calls, h)): State<(RpcCalls, RpcHandler)>,
                 uri: axum::http::Uri,
                 axum::Json(body): axum::Json<Value>| async move {
                    let path = uri.path().to_owned();
                    calls.lock().unwrap().push((path.clone(), body.clone()));
                    let (status, resp) = h(path, body);
                    (status, axum::Json(resp)).into_response()
                },
            ),
        )
        .with_state((calls_c, handler));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{addr}"), calls)
}

#[tokio::test(flavor = "current_thread")]
async fn portal_plan_rehearses_applies_and_rejects_bad_credentials() {
    let (origin, calls) = start_rpc_server(|_path, body| {
        let applied = body
            .get("p_apply")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        (
            StatusCode::OK,
            json!({
                "format": "luminovia.platform.result",
                "version": 1,
                "applied": applied,
                "results": []
            }),
        )
    })
    .await;
    let dir = TempDir::new().unwrap();
    let plan = dir.path().join("plan.json");
    fs::write(
        &plan,
        json!({
            "format": "luminovia.platform.plan",
            "version": 1,
            "operations": [{"key": "read_co", "kind": "company", "action": "read"}]
        })
        .to_string(),
    )
    .unwrap();

    let mut env = BTreeMap::new();
    env.insert(
        "LUMINOVIA_API_BASE_URL".to_owned(),
        format!("{origin}/backend"),
    );
    env.insert(
        "LUMINOVIA_PUBLISHABLE_KEY".to_owned(),
        "sb_publishable_fictional".to_owned(),
    );
    env.insert("LUMINOVIA_ACCESS_TOKEN".to_owned(), jwt("authenticated"));

    let out = portal_plan_impl(
        &["--file".to_owned(), plan.to_string_lossy().into_owned()],
        &env,
    )
    .await
    .unwrap()
    .unwrap();
    let parsed: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(parsed["applied"], false);
    assert_eq!(calls.lock().unwrap().len(), 1);

    let mut bad_env = env.clone();
    bad_env.insert("LUMINOVIA_ACCESS_TOKEN".to_owned(), jwt("service_role"));
    let (code, _) = portal_plan_impl(
        &["--file".to_owned(), plan.to_string_lossy().into_owned()],
        &bad_env,
    )
    .await
    .unwrap_err();
    assert_eq!(code, 2);
}

#[tokio::test(flavor = "current_thread")]
async fn academy_workflow_validates_inputs_and_handles_204() {
    let (origin, _) = start_rpc_server(|path, _| {
        if path.ends_with("cancel_client_request") {
            (StatusCode::NO_CONTENT, Value::Null)
        } else {
            (StatusCode::OK, json!(["jobs.manage"]))
        }
    })
    .await;
    let mut env = BTreeMap::new();
    env.insert("LUMINOVIA_API_BASE_URL".to_owned(), origin);
    env.insert("LUMINOVIA_PUBLISHABLE_KEY".to_owned(), jwt("anon"));
    env.insert("LUMINOVIA_ACCESS_TOKEN".to_owned(), jwt("authenticated"));

    let (code, body) = academy_workflow_impl(&["portal-permissions".to_owned()], "{}", &env)
        .await
        .unwrap();
    assert_eq!(code, 0);
    assert_eq!(body.unwrap(), r#"["jobs.manage"]"#);

    let (code2, body2) = academy_workflow_impl(
        &["cancel-portal-course-request".to_owned()],
        r#"{"p_request_id":"e3333333-3333-4333-8333-333333333333"}"#,
        &env,
    )
    .await
    .unwrap();
    assert_eq!(code2, 0);
    assert!(body2.is_none());

    let (err_code, _) = academy_workflow_impl(
        &["invite-account".to_owned()],
        r#"{"mode":"invite","password":"secret"}"#,
        &env,
    )
    .await
    .unwrap_err();
    assert_eq!(err_code, 2);
}
