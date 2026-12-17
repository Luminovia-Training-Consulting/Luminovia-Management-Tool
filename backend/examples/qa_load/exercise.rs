//! Exercise the same public routes as authenticated instructors, never the
//! privileged setup client. Only bounded, validated responses enter the report.
use super::{
    Check,
    fixture::{Actor, Fixture},
    samples::{self, Sample},
    uuid,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use jiff::Timestamp;
use luminovia_backend::identifiers::canonical_uuid;
use reqwest::{Client, Method, RequestBuilder, Response, Url};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::task::JoinSet;

pub(super) const ROUNDS: usize = 3;
const FILE_ACTORS: usize = 2;
pub(super) const TRANSFERS: usize = ROUNDS * FILE_ACTORS;
const SIZE: usize = 512 * 1024;
const FILES: &str = "functions/v1/files";

#[derive(Serialize)]
struct Event<'a> {
    id: &'a str,
    user_id: &'a str,
    title: &'static str,
    starts_at: &'a str,
    ends_at: &'a str,
    time_zone: &'static str,
}
struct Person {
    actor: Actor,
    event: String,
    calendar: Url,
}
struct Burst {
    client: Client,
    base: Url,
    data: String,
    hash: [u8; 32],
    current: AtomicUsize,
    peak: AtomicUsize,
}
type Observation = Sample<Value>;
#[derive(Default)]
struct Results {
    auth: Vec<Observation>,
    marketplace: Vec<Observation>,
    calendar: Vec<Observation>,
    uploads: Vec<Observation>,
    downloads: Vec<Observation>,
}
async fn json_body(response: Response) -> Option<Value> {
    serde_json::from_slice(&samples::body(response, 2 * 1024 * 1024).await?).ok()
}

impl Burst {
    async fn observe<F: Future<Output = Option<Value>>>(
        &self,
        request: RequestBuilder,
        bytes: usize,
        check: impl FnOnce(Response) -> F,
    ) -> Observation {
        let now = self.current.fetch_add(1, Ordering::Relaxed) + 1;
        self.peak.fetch_max(now, Ordering::Relaxed);
        let sample = samples::request(&self.base, request, bytes, check).await;
        self.current.fetch_sub(1, Ordering::Relaxed);
        sample
    }
    async fn participant(&self, person: &Person, upload: Option<String>) -> Results {
        let mut results = Results::default();
        let id = &person.actor.id;
        let headers = &person.actor.headers;
        let get = |url| self.client.get(url).headers(headers.clone());
        let post = |path: &str| {
            self.client
                .post(format!("{}{path}", self.base))
                .headers(headers.clone())
        };
        results.auth.push(
            self.observe(get(format!("{}auth/v1/user", self.base)), 0, |r| async {
                (json_body(r).await?["id"] == *id).then_some(Value::Null)
            })
            .await,
        );
        // This is the gateway's public job discovery contract, also served by
        // invoice_repository::jobs::discovery on the Rust profile.
        let search = post("rest/v1/rpc/job_discovery").json(&json!({"p_filters":{},"p_limit":20}));
        results.marketplace.push(
            self.observe(search, 0, |r| async {
                let count = json_body(r).await?["items"].as_array()?.len();
                (count <= 20).then_some(json!(count))
            })
            .await,
        );
        results.calendar.push(
            self.observe(get(person.calendar.to_string()), 0, |r| async {
                let events = json_body(r).await?;
                (events.as_array()?.len() == 1 && events[0]["id"] == person.event)
                    .then_some(Value::Null)
            })
            .await,
        );
        if let Some(client_id) = upload {
            let req = file_request(post(FILES), &client_id, &self.data);
            let mut up = self
                .observe(req, SIZE, |r| async {
                    let response = json_body(r).await?;
                    let doc = &response["document"];
                    let key = doc["id"].as_str()?;
                    let version = doc["current_version_id"].as_str()?;
                    (doc["status"] == "clean"
                        && doc["owner_id"] == *id
                        && canonical_uuid(key)
                        && canonical_uuid(version))
                    .then(|| json!({"action":"download","id":key,"version_id":version}))
                })
                .await;
            if let Some(payload) = up.value.take() {
                results.downloads.push(
                    self.observe(post(FILES).json(&payload), SIZE, |r| async {
                        let bytes = samples::body(r, SIZE).await?;
                        (bytes.len() == SIZE
                            && <[u8; 32]>::from(Sha256::digest(&bytes)) == self.hash)
                            .then_some(Value::Null)
                    })
                    .await,
                );
            }
            results.uploads.push(up);
        }
        results
    }
}

// File contents use standard base64, which cannot contain the hyphenated
// delimiter. All other fields are constants or generated UUIDs.
fn file_request(req: RequestBuilder, id: &str, data: &str) -> RequestBuilder {
    let boundary = format!("qa-file-{id}");
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"fictional-load-material.txt\"\r\nContent-Type: text/plain\r\n\r\n{data}\r\n"
    );
    for (name, value) in [
        ("scope", "personal"),
        ("kind", "material"),
        ("client_id", id),
    ] {
        body.push_str(&format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
        ));
    }
    body.push_str(&format!("--{boundary}--\r\n"));
    req.header(
        "Content-Type",
        format!("multipart/form-data; boundary={boundary}"),
    )
    .body(body)
}

async fn setup(fixture: &mut Fixture, sessions: usize) -> Check<Vec<Arc<Person>>> {
    let now = Timestamp::now();
    let at = |hours| {
        now.checked_add(Duration::from_secs(hours * 3600u64))
            .map(|t| t.to_string())
            .map_err(|_| "invalid event window")
    };
    let (start, end, from, until) = (at(24)?, at(25)?, now.to_string(), at(168)?);
    let mut people = Vec::with_capacity(sessions);
    for index in 0..sessions {
        let actor = fixture.actor(&format!("load-teacher-{index}")).await?;
        let mut calendar = fixture
            .base
            .join("rest/v1/personal_events")
            .map_err(|_| "invalid base")?;
        calendar
            .query_pairs_mut()
            .append_pair("select", "id")
            .append_pair("user_id", &format!("eq.{}", actor.id))
            .append_pair("starts_at", &format!("lt.{until}"))
            .append_pair("ends_at", &format!("gt.{from}"))
            .append_pair("limit", "2");
        people.push(Arc::new(Person {
            actor,
            event: uuid()?,
            calendar,
        }));
    }
    let events: Vec<_> = people
        .iter()
        .map(|p| Event {
            id: &p.event,
            user_id: &p.actor.id,
            title: "Fictional load calendar event",
            starts_at: &start,
            ends_at: &end,
            time_zone: "UTC",
        })
        .collect();
    let response = fixture
        .service(Method::POST, "/rest/v1/personal_events")
        .json(&events)
        .send()
        .await
        .map_err(|_| "event setup failed")?;
    if !response.status().is_success() {
        return Err("event setup rejected");
    }
    Ok(people)
}

pub(super) async fn run(fixture: &mut Fixture, sessions: usize) -> Check<Value> {
    if !matches!(sessions, 15 | 25) {
        return Err("invalid concurrency");
    }
    let people = setup(fixture, sessions).await?;
    let mut bytes = vec![0; SIZE * 3 / 4];
    getrandom::fill(&mut bytes).map_err(|_| "randomness unavailable")?;
    let data = STANDARD.encode(bytes);
    let burst = Arc::new(Burst {
        client: fixture.client.clone(),
        base: fixture.base.clone(),
        hash: Sha256::digest(&data).into(),
        data,
        current: AtomicUsize::new(0),
        peak: AtomicUsize::new(0),
    });
    let mut ids = (0..TRANSFERS).map(|_| uuid()).collect::<Check<Vec<_>>>()?;
    let mut all = Results::default();
    let started = Timestamp::now().to_string();
    let clock = Instant::now();
    for round in 0..ROUNDS {
        let mut tasks = JoinSet::new();
        for (index, p) in people.iter().enumerate() {
            let upload = if index / FILE_ACTORS == round {
                ids.pop()
            } else {
                None
            };
            let (burst, p) = (burst.clone(), p.clone());
            tasks.spawn(async move { burst.participant(&p, upload).await });
        }
        let mut failed = false;
        while let Some(answer) = tasks.join_next().await {
            let Ok(result) = answer else {
                failed = true;
                continue;
            };
            all.auth.extend(result.auth);
            all.marketplace.extend(result.marketplace);
            all.calendar.extend(result.calendar);
            all.uploads.extend(result.uploads);
            all.downloads.extend(result.downloads);
        }
        if failed {
            return Err("participant task failed");
        }
    }
    let rows: u64 = all
        .marketplace
        .iter()
        .filter_map(|s| s.value.as_ref()?.as_u64())
        .sum();
    Ok(
        json!({"scope":"owned_disposable_qa","startedAt":started,"wallMs":clock.elapsed().as_millis(),
        "sessions":sessions,"rounds":ROUNDS,"peakRequests":burst.peak.load(Ordering::Relaxed),"fileBytes":SIZE,
        "plannedTransfersPerDirection":TRANSFERS,"marketplaceRows":rows,
        "operations":{"auth":samples::summarize(&all.auth),"marketplace":samples::summarize(&all.marketplace),
        "calendar":samples::summarize(&all.calendar),"file_upload":samples::summarize(&all.uploads),"file_download":samples::summarize(&all.downloads)}}),
    )
}
