//! Browser verification harness for the cookie-free SCORM 1.2 launcher.
//!
//! Ported from `scorm-runtime/browser-check.mjs`.

use super::scorm_host::{ScormHostConfig, build_scorm_router, resolve_scorm_root};
use axum::{
    Json, Router,
    body::Body,
    extract::{Request, State},
    http::{StatusCode, header},
    response::Response,
    routing::post,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::fs::File;
use std::io::Read;
use std::net::Ipv4Addr;
use std::path::Path;
use std::process::{ExitCode, Stdio};
use std::sync::Arc;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::sync::{Mutex, Notify, watch};
use zip::ZipArchive;

struct ReferenceSample {
    launch_path: String,
    entries: Vec<(String, String)>,
}

fn load_reference_sample(path: &Path) -> Result<ReferenceSample, String> {
    let file = File::open(path).map_err(|e| format!("failed to open {}: {e}", path.display()))?;
    let mut zip = ZipArchive::new(file).map_err(|e| format!("invalid SCORM zip: {e}"))?;
    let mut manifest_xml = String::new();
    let mut entries = Vec::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().map_err(|e| e.to_string())?.into_owned();
        let mut bytes = Vec::new();
        (&mut entry)
            .take(32 * 1024 * 1024)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if name.eq_ignore_ascii_case("imsmanifest.xml") {
            manifest_xml = String::from_utf8_lossy(&bytes).into_owned();
        } else {
            entries.push((name, STANDARD.encode(&bytes)));
        }
    }
    let href = extract_first_sco_href(&manifest_xml)
        .ok_or_else(|| "SCORM reference manifest missing launch href".to_owned())?;
    Ok(ReferenceSample {
        launch_path: href,
        entries,
    })
}

fn extract_first_sco_href(xml: &str) -> Option<String> {
    let resource_pos = xml.find("<resource")?;
    let tag_end = xml[resource_pos..].find('>')? + resource_pos;
    let tag = &xml[resource_pos..tag_end];
    let href_pos = tag.find("href=\"")? + 6;
    let href_end = tag[href_pos..].find('"')? + href_pos;
    let href = &tag[href_pos..href_end];
    Some(href.split(['?', '#']).next().unwrap_or(href).to_owned())
}

#[derive(Clone)]
struct PortalCheckState {
    portal_origin: String,
    runner_origin: String,
    committed: Arc<Mutex<Option<Value>>>,
    notify: Arc<Notify>,
    remote_requests: Arc<Mutex<Vec<String>>>,
    reference: Option<Arc<ReferenceSample>>,
}

const SCORM_BROWSER_SCRIPT: &str = r##"import assert from "node:assert/strict";
import { chromium } from "playwright";

const portalOrigin = process.env.SCORM_CHECK_PORTAL_ORIGIN;
const runnerOrigin = process.env.SCORM_CHECK_RUNNER_ORIGIN;
const hasReference = process.env.SCORM_CHECK_HAS_REFERENCE === "1";

const browser = await chromium.launch();
try {
  const page = await browser.newPage({ serviceWorkers: "allow" });
  await page.goto(portalOrigin);
  const runner = page.frameLocator("iframe");
  const lesson = runner.frameLocator("iframe");
  const output = lesson.locator("output");
  await output.getByText("Initial lesson", { exact: true }).waitFor();
  await lesson.frameLocator('iframe[title="Nested lesson"]').getByRole("heading", { name: "Nested introduction" }).waitFor();
  assert.equal(await output.evaluate((el) => el.ownerDocument.defaultView.getComputedStyle(el).color), "rgb(0, 80, 0)");
  await lesson.getByRole("link", { name: "Notes" }).press("Enter");
  await lesson.getByRole("heading", { name: "Reviewed notes" }).waitFor();
  assert.equal(await lesson.locator("h2").evaluate((el) => el.ownerDocument.location.hash), "#remark");
  await lesson.locator("img").evaluate((img) => img.decode().catch(() => undefined));
  assert.equal(await lesson.locator("img").evaluate((img) => img.naturalWidth), 0);
  await lesson.getByRole("link", { name: "Return to lesson" }).click();
  await output.getByText("Initial lesson", { exact: true }).waitFor();
  await lesson.getByRole("button", { name: "Complete lesson" }).click();
  await page.waitForFunction(() => window.__scormCommitted === true, null, { timeout: 5000 });
  await page.reload();
  await output.getByText("Page 2", { exact: true }).waitFor();
  console.log("PASS isolated Chromium SCORM scripts, local navigation, commit and bookmark resume.");

  const assetPage = await browser.newPage({ bypassCSP: true });
  try {
    await assetPage.goto(portalOrigin + "/blob");
    const blobLesson = assetPage.frameLocator("iframe").frameLocator("iframe");
    await blobLesson.locator("output").getByText("Page 2", { exact: true }).waitFor();
    const frame = assetPage.frames().find((f) => f.url().endsWith("/scorm/session/course/lesson.html"));
    assert.ok(frame);
    const media = await frame.evaluate(async () => {
      const file = "/scorm/session/course/asset.mp4";
      const full = await globalThis["fetch"](file);
      const head = await globalThis["fetch"](file, { method: "HEAD" });
      const range = await globalThis["fetch"](file, { headers: { Range: "bytes=10-14" } });
      const unavailable = await globalThis["fetch"]("/scorm/session/course/asset.pdf");
      return {
        full: [full.status, full.headers.get("content-type"), await full.text()],
        head: [head.status, head.headers.get("content-length"), await head.text()],
        range: [range.status, range.headers.get("content-range"), await range.text()],
        unavailable: unavailable.status,
      };
    });
    assert.deepEqual(media, {
      full: [200, "video/mp4", "fictional media"],
      head: [200, "15", ""],
      range: [206, "bytes 10-14/15", "media"],
      unavailable: 404,
    });
    console.log("PASS isolated Chromium SCORM Blob transport, media, HEAD, byte ranges and the existing PDF exclusion.");
  } finally {
    await assetPage.close();
  }

  if (hasReference) {
    const samplePage = await browser.newPage();
    try {
      await samplePage.goto(portalOrigin + "/reference");
      const sampleLesson = samplePage.frameLocator("iframe").frameLocator("iframe");
      const content = sampleLesson.frameLocator("#contentFrame");
      await content.getByRole("heading", { name: "Play of the game" }).waitFor();
      await sampleLesson.getByRole("button", { name: /Next/ }).click();
      await content.getByRole("heading", { name: /par/i }).first().waitFor();
      console.log("PASS SCORM 1.2 Basic Run-Time reference package preflight, launch and two content pages.");
    } finally {
      await samplePage.close();
    }
  }
} finally {
  await browser.close();
}
"##;

async fn handle_portal_check(State(state): State<PortalCheckState>, req: Request) -> Response {
    let path = req.uri().path().to_owned();
    if path.starts_with("/remote") {
        state.remote_requests.lock().await.push(path);
        return Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Body::empty())
            .unwrap_or_default();
    }

    let launch = "01816516-4365-44e9-a29a-eea36c41b731";
    let use_blobs = path == "/blob";
    let sample = if path == "/reference" {
        state.reference.as_ref()
    } else {
        None
    };
    let committed = state
        .committed
        .lock()
        .await
        .clone()
        .unwrap_or_else(|| json!({}));

    let sci = r#"
  const api = window.parent.API;
  api.LMSGetValue("cmi.core.lesson_location");
  if (api.LMSGetLastError() === "301" && api.LMSInitialize("") !== "true")
    throw Error("Missing SCORM API");
  document.querySelector("output").textContent = window.parent.API.LMSGetValue("cmi.core.lesson_location") || "Initial lesson";
  document.querySelector("button").onclick = () => {
    if (window.parent.API.LMSSetValue("cmi.core.lesson_location", "Page 2") !== "true") throw Error("Set bookmark");
    window.parent.API.LMSSetValue("cmi.core.lesson_status", "completed");
    window.parent.API.LMSSetValue("cmi.core.exit", "suspend");
    if (window.parent.API.LMSFinish("") !== "true") throw Error("Finish lesson");
  };
"#;

    let files_expr = if let Some(ref_sample) = sample {
        let encoded = serde_json::to_string(&ref_sample.entries).unwrap_or_else(|_| "[]".into());
        format!(
            "{encoded}.map(([name, encoded]) => [name, Uint8Array.from(atob(encoded), (character) => character.charCodeAt(0))])"
        )
    } else {
        let portal_origin = &state.portal_origin;
        let sci_json = serde_json::to_string(sci).unwrap_or_default();
        format!(
            r#"[
            ["course/lesson.html", encode('<!doctype html><html><head><link rel="stylesheet" href="lesson.css"></head><body><output></output><a href="pages/notes.html#remark">Notes</a><iframe title="Nested lesson"></iframe><script>document.querySelector("iframe").src = "pages/intro.html";<' + '/script><button type="button">Complete lesson</button><script src="lesson.js"><' + '/script></body></html>')],
            ["course/pages/notes.html", encode('<!doctype html><html><body><h2 id="remark">Reviewed notes</h2><a href="../lesson.html">Return to lesson</a><img src="{portal_origin}/remote.png" alt="Remote image"><iframe title="Remote page" src="{portal_origin}/remote-frame"></iframe></body></html>')],
            ["course/pages/intro.html", encode('<!doctype html><html><body><h2>Nested introduction</h2></body></html>')],
            ["course/lesson.js", encode({sci_json})],
            ["course/lesson.css", encode("output{{color:rgb(0, 80, 0)}}")],
            ["course/asset.mp4", encode("fictional media")],
            ["course/asset.pdf", encode("unsupported document")],
          ]"#
        )
    };

    let launch_path = sample
        .map(|s| s.launch_path.as_str())
        .unwrap_or("course/lesson.html");
    let runner_origin_json = serde_json::to_string(&state.runner_origin).unwrap_or_default();
    let launch_json = serde_json::to_string(launch).unwrap_or_default();
    let launch_path_json = serde_json::to_string(launch_path).unwrap_or_default();
    let committed_json = serde_json::to_string(&committed).unwrap_or_else(|_| "{}".into());

    let html = format!(
        r#"<!doctype html><html lang="en"><title>Course launcher test</title><script>
window.addEventListener("message", (event) => {{
  const runner = document.querySelector("iframe");
  if (event.origin !== {runner_origin_json} || event.source !== runner.contentWindow || event.data?.launch !== {launch_json}) return;
  if (event.data.type === "scorm:ready") {{
    if ({use_blobs} && event.data.assetFormat !== "blob") throw new Error("Missing Blob support");
    const encode = (value) => {{
      const bytes = new TextEncoder().encode(value);
      return {use_blobs} ? new Blob([bytes]) : bytes;
    }};
    const files = {files_expr};
    runner.contentWindow.postMessage({{
      type: "scorm:launch", launch: {launch_json}, title: "Active lesson", path: {launch_path_json},
      files,
      cmi: {committed_json},
      adapter: {{ studentId: "pseudonym", studentName: "Learner", totalTime: "0000:00:00.00", launchData: "", masteryScore: null }},
    }}, {runner_origin_json}, {use_blobs} ? [] : files.map(([, bytes]) => bytes.buffer));
  }}
  if (event.data.type === "scorm:commit") {{
    fetch("/__scorm_commit", {{ method: "POST", headers: {{"Content-Type":"application/json"}}, body: JSON.stringify(event.data.cmi) }})
      .then(() => {{ window.__scormCommitted = true; }});
  }}
}});
</script><iframe title="SCORM launcher" sandbox="allow-scripts allow-same-origin" referrerpolicy="no-referrer" src="{}/launch#{launch}"></iframe></html>"#,
        state.runner_origin
    );

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/html;charset=utf-8")
        .body(Body::from(html))
        .unwrap_or_default()
}

async fn handle_scorm_commit(
    State(state): State<PortalCheckState>,
    Json(payload): Json<Value>,
) -> StatusCode {
    *state.committed.lock().await = Some(payload);
    state.notify.notify_waiters();
    StatusCode::NO_CONTENT
}

/// CLI entrypoint for `--scorm-browser-check`.
pub async fn run_scorm_browser_check(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --scorm-browser-check");
        return ExitCode::SUCCESS;
    }
    if ScormHostConfig::new(
        "https://portal.training.example",
        "scorm.training.example",
        None,
    )
    .is_ok()
    {
        eprintln!("Expected SCORM host config to reject same-registrable-domain origins");
        return ExitCode::FAILURE;
    }
    let reference = match std::env::var("SCORM_REFERENCE_SAMPLE") {
        Ok(p) if !p.is_empty() => match load_reference_sample(Path::new(&p)) {
            Ok(s) => Some(Arc::new(s)),
            Err(err) => {
                eprintln!("{err}");
                return ExitCode::FAILURE;
            }
        },
        _ => None,
    };

    let Ok(portal_listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await else {
        eprintln!("failed to bind portal test listener");
        return ExitCode::FAILURE;
    };
    let portal_port = portal_listener.local_addr().map(|a| a.port()).unwrap_or(0);
    let portal_origin = format!("http://127.0.0.1:{portal_port}");

    let Ok(scorm_listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await else {
        eprintln!("failed to bind SCORM test listener");
        return ExitCode::FAILURE;
    };
    let scorm_port = scorm_listener.local_addr().map(|a| a.port()).unwrap_or(0);
    let runner_host = format!("127.0.0.1:{scorm_port}");
    let runner_origin = format!("http://{runner_host}");

    let scorm_cfg = match ScormHostConfig::new(&portal_origin, "", Some(&runner_host)) {
        Ok(c) => c,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::FAILURE;
        }
    };
    let scorm_router = match build_scorm_router(scorm_cfg, &resolve_scorm_root()) {
        Ok(r) => r,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::FAILURE;
        }
    };

    let committed = Arc::new(Mutex::new(None));
    let remote_requests = Arc::new(Mutex::new(Vec::new()));
    let portal_state = PortalCheckState {
        portal_origin: portal_origin.clone(),
        runner_origin: runner_origin.clone(),
        committed: committed.clone(),
        notify: Arc::new(Notify::new()),
        remote_requests: remote_requests.clone(),
        reference: reference.clone(),
    };
    let portal_router = Router::new()
        .route("/__scorm_commit", post(handle_scorm_commit))
        .fallback(handle_portal_check)
        .with_state(portal_state);

    let (shutdown_tx, mut shutdown_rx1) = watch::channel(false);
    let mut shutdown_rx2 = shutdown_tx.subscribe();
    tokio::spawn(async move {
        let _ = axum::serve(scorm_listener, scorm_router)
            .with_graceful_shutdown(async move {
                let _ = shutdown_rx1.changed().await;
            })
            .await;
    });
    tokio::spawn(async move {
        let _ = axum::serve(portal_listener, portal_router)
            .with_graceful_shutdown(async move {
                let _ = shutdown_rx2.changed().await;
            })
            .await;
    });

    let mut cmd = tokio::process::Command::new("node");
    cmd.args(["--input-type=module", "-"])
        .env("SCORM_CHECK_PORTAL_ORIGIN", &portal_origin)
        .env("SCORM_CHECK_RUNNER_ORIGIN", &runner_origin)
        .env(
            "SCORM_CHECK_HAS_REFERENCE",
            if reference.is_some() { "1" } else { "0" },
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(err) => {
            eprintln!("failed to launch Playwright SCORM browser check: {err}");
            let _ = shutdown_tx.send(true);
            return ExitCode::FAILURE;
        }
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(SCORM_BROWSER_SCRIPT.as_bytes()).await;
    }
    let status = child.wait().await;
    let _ = shutdown_tx.send(true);

    let Ok(exit) = status else {
        return ExitCode::FAILURE;
    };
    if !exit.success() {
        return ExitCode::FAILURE;
    }
    if !remote_requests.lock().await.is_empty() {
        eprintln!("Unexpected remote requests recorded during SCORM check");
        return ExitCode::FAILURE;
    }
    let guard = committed.lock().await;
    let Some(cmi) = guard.as_ref() else {
        eprintln!("SCORM commit not delivered");
        return ExitCode::FAILURE;
    };
    if cmi["cmi.core.lesson_status"] != "completed"
        || cmi["cmi.core.exit"] != "suspend"
        || cmi["cmi.core.lesson_location"] != "Page 2"
    {
        eprintln!("Unexpected SCORM committed state");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
