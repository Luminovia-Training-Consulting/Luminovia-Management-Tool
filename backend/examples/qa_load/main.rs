//! Optional, bounded diagnostic for the owned, disposable QA stack.
mod cleanup {
    use std::collections::{BTreeMap, BTreeSet};

    use luminovia_backend::identifiers::canonical_uuid;
    use reqwest::{Method, RequestBuilder, header::CONTENT_RANGE};
    use serde::Deserialize;
    use serde_json::json;

    const MAX_OWNER_IDS: usize = 64;
    const MAX_DOCUMENTS: usize = 512;
    const MAX_VERSIONS: usize = 512;
    const MAX_RESPONSE_BYTES: usize = 1024 * 1024;

    #[derive(Debug, Deserialize)]
    struct DocumentRow {
        id: String,
        owner_id: String,
    }

    #[derive(Debug, Deserialize)]
    struct VersionRow {
        id: String,
        document_id: String,
        object_path: String,
    }

    fn owned_object_path(path: &str, owner: &str, document: &str, version: &str) -> bool {
        let mut parts = path.split('/');
        parts.next() == Some(owner)
            && parts.next() == Some(document)
            && parts.next() == Some(version)
            && parts.next().is_none()
    }

    async fn fetch_rows<T: for<'de> Deserialize<'de>>(
        request: RequestBuilder,
        max_rows: usize,
    ) -> Result<Vec<T>, &'static str> {
        let response = request
            .header("Prefer", "count=exact")
            .header("Range", format!("0-{}", max_rows.saturating_sub(1)))
            .send()
            .await
            .map_err(|_| "QA cleanup request failed")?;
        if !response.status().is_success() {
            return Err("QA cleanup request was rejected");
        }
        let total = response
            .headers()
            .get(CONTENT_RANGE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.rsplit_once('/').map(|(_, total)| total))
            .and_then(|total| total.parse::<usize>().ok())
            .ok_or("QA cleanup row count was unavailable")?;
        if total > max_rows {
            return Err("QA cleanup row count exceeded its bound");
        }
        let body = super::samples::body(response, MAX_RESPONSE_BYTES)
            .await
            .ok_or("QA cleanup response exceeded its bound")?;
        let rows: Vec<T> =
            serde_json::from_slice(&body).map_err(|_| "QA cleanup response was invalid")?;
        if rows.len() != total {
            return Err("QA cleanup response was truncated");
        }
        Ok(rows)
    }

    async fn completed(request: RequestBuilder) -> Result<(), &'static str> {
        let response = request
            .send()
            .await
            .map_err(|_| "QA cleanup request failed")?;
        if !response.status().is_success() {
            return Err("QA cleanup request was rejected");
        }
        let _ = super::samples::body(response, MAX_RESPONSE_BYTES)
            .await
            .ok_or("QA cleanup response exceeded its bound")?;
        Ok(())
    }

    fn in_filter(ids: &[String]) -> String {
        format!("in.({})", ids.join(","))
    }

    /// Delete only documents, versions, storage objects and personal events that
    /// are provably owned by the disposable fixture accounts.
    pub(super) async fn rows(
        fixture: &super::fixture::Fixture,
        owned_ids: &[String],
    ) -> Result<(), &'static str> {
        if owned_ids.is_empty() {
            return Ok(());
        }
        if owned_ids.len() > MAX_OWNER_IDS
            || owned_ids.iter().any(|id| !canonical_uuid(id))
            || owned_ids.iter().collect::<BTreeSet<_>>().len() != owned_ids.len()
        {
            return Err("QA cleanup owner list was invalid");
        }

        let owners_filter = in_filter(owned_ids);
        let documents: Vec<DocumentRow> = fetch_rows(
            fixture.service(Method::GET, "/rest/v1/documents").query(&[
                ("select", "id,owner_id"),
                ("owner_id", owners_filter.as_str()),
            ]),
            MAX_DOCUMENTS,
        )
        .await?;
        let owner_set: BTreeSet<&str> = owned_ids.iter().map(String::as_str).collect();
        let mut document_owners = BTreeMap::new();
        for document in documents {
            if !canonical_uuid(&document.id)
                || !owner_set.contains(document.owner_id.as_str())
                || document_owners
                    .insert(document.id, document.owner_id)
                    .is_some()
            {
                return Err("QA cleanup returned a document outside fixture ownership");
            }
        }
        let document_ids: Vec<String> = document_owners.keys().cloned().collect();
        if !document_ids.is_empty() {
            let document_filter = in_filter(&document_ids);
            let versions: Vec<VersionRow> = fetch_rows(
                fixture
                    .service(Method::GET, "/rest/v1/document_versions")
                    .query(&[
                        ("select", "id,document_id,object_path"),
                        ("document_id", document_filter.as_str()),
                    ]),
                MAX_VERSIONS,
            )
            .await?;
            let mut seen_versions = BTreeSet::new();
            let mut paths = Vec::with_capacity(versions.len());
            for version in versions {
                let Some(owner) = document_owners.get(&version.document_id) else {
                    return Err("QA cleanup returned a version outside fixture ownership");
                };
                if !canonical_uuid(&version.id)
                    || !owned_object_path(
                        &version.object_path,
                        owner,
                        &version.document_id,
                        &version.id,
                    )
                    || !seen_versions.insert(version.id)
                {
                    return Err("QA cleanup returned an invalid owned storage path");
                }
                paths.push(version.object_path);
            }
            if !paths.is_empty() {
                for bucket in ["portal-quarantine", "portal-clean"] {
                    completed(
                        fixture
                            .service(Method::DELETE, &format!("/storage/v1/object/{bucket}"))
                            .json(&json!({"prefixes": &paths})),
                    )
                    .await?;
                }
            }
            completed(
                fixture
                    .service(Method::PATCH, "/rest/v1/documents")
                    .query(&[("id", &in_filter(&document_ids))])
                    .json(&json!({"current_version_id": null})),
            )
            .await?;
            completed(
                fixture
                    .service(Method::DELETE, "/rest/v1/document_versions")
                    .query(&[("document_id", &in_filter(&document_ids))]),
            )
            .await?;
            completed(
                fixture
                    .service(Method::DELETE, "/rest/v1/documents")
                    .query(&[("id", &in_filter(&document_ids))]),
            )
            .await?;
        }
        completed(
            fixture
                .service(Method::DELETE, "/rest/v1/personal_events")
                .query(&[("user_id", &in_filter(owned_ids))]),
        )
        .await?;
        completed(
            fixture
                .service(Method::DELETE, "/rest/v1/audit_events")
                .query(&[("actor_id", &in_filter(owned_ids))]),
        )
        .await?;
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn storage_path_must_match_owner_document_and_version() {
            let owner = "11b11111-2222-4333-8444-555555555555";
            let document = "22b22222-2222-4333-8444-555555555555";
            let version = "33b33333-2222-4333-8444-555555555555";
            assert!(owned_object_path(
                &format!("{owner}/{document}/{version}"),
                owner,
                document,
                version
            ));
            assert!(!owned_object_path(
                &format!("{owner}/{document}/{version}/extra"),
                owner,
                document,
                version
            ));
            assert!(!owned_object_path(
                &format!("{document}/{document}/{version}"),
                owner,
                document,
                version
            ));
            assert!(canonical_uuid(owner));
            assert!(!canonical_uuid(&owner.to_uppercase()));
        }
    }
}
mod exercise {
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
            let search =
                post("rest/v1/rpc/job_discovery").json(&json!({"p_filters":{},"p_limit":20}));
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
}
mod fixture {
    use super::target::Target;
    use luminovia_backend::identifiers::canonical_uuid;
    use reqwest::{
        Client, Method, RequestBuilder, Url,
        header::{AUTHORIZATION, HeaderMap, HeaderValue},
    };
    use serde_json::{Value, json};

    pub(super) struct Fixture {
        pub(super) client: Client,
        pub(super) base: Url,
        anon: String,
        service_key: String,
        password: String,
        session_limit: usize,
        pub(super) owned_ids: Vec<String>,
    }

    pub(super) struct Actor {
        pub(super) id: String,
        pub(super) headers: HeaderMap,
    }

    async fn send_ok(
        request: RequestBuilder,
        failure: &'static str,
    ) -> Result<reqwest::Response, &'static str> {
        let response = request.send().await.map_err(|_| failure)?;
        if response.status().is_success() {
            Ok(response)
        } else {
            Err(failure)
        }
    }

    async fn json_ok(
        request: RequestBuilder,
        failure: &'static str,
    ) -> Result<Value, &'static str> {
        let response = send_ok(request, failure).await?;
        let bytes = super::samples::body(response, 64 * 1024)
            .await
            .ok_or(failure)?;
        serde_json::from_slice(&bytes).map_err(|_| failure)
    }

    impl Fixture {
        pub(super) fn new(target: &Target) -> Result<Self, &'static str> {
            if !matches!(target.sessions, 15 | 25)
                || target.anon.is_empty()
                || target.service.is_empty()
                || target.password.is_empty()
                || target.base.scheme() != "http"
                || target.base.host_str() != Some("127.0.0.1")
                || target.base.path() != "/"
                || target.base.query().is_some()
                || target.base.fragment().is_some()
                || !target.base.username().is_empty()
                || target.base.password().is_some()
            {
                return Err("invalid QA fixture settings");
            }
            let client = Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(std::time::Duration::from_secs(10))
                .build()
                .map_err(|_| "could not initialize QA HTTP client")?;
            Ok(Self {
                client,
                base: target.base.clone(),
                anon: target.anon.clone(),
                service_key: target.service.clone(),
                password: target.password.clone(),
                session_limit: target.sessions,
                owned_ids: Vec::new(),
            })
        }

        pub(super) async fn actor(&mut self, name: &str) -> Result<Actor, &'static str> {
            if self.owned_ids.len() >= self.session_limit
                || name.is_empty()
                || name.len() > 48
                || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            {
                return Err("invalid QA actor request");
            }
            let email = format!("qa-{name}-{}@example.invalid", crate::uuid()?);
            let created: Value = json_ok(
                self.service(Method::POST, "/auth/v1/admin/users").json(
                    &json!({"email": email, "password": self.password, "email_confirm": true}),
                ),
                "could not create QA account",
            )
            .await?;
            let id = created
                .get("id")
                .or_else(|| created.get("user").and_then(|u| u.get("id")))
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
                .ok_or("invalid QA account response")?
                .to_owned();
            if !canonical_uuid(&id) {
                return Err("invalid QA account response");
            }
            self.owned_ids.push(id.clone());

            send_ok(
                self.service(Method::POST, "/rest/v1/user_roles")
                    .header("Prefer", "return=minimal")
                    .json(&json!({"user_id": id, "role": "lecturer"})),
                "could not assign QA role",
            )
            .await?;

            send_ok(
                self.service(Method::PATCH, &format!("/rest/v1/profiles?id=eq.{id}"))
                    .header("Prefer", "return=minimal")
                    .json(&json!({"display_name": format!("Fictional {name}")})),
                "could not name QA account",
            )
            .await?;

            let signed_in: Value = json_ok(
                self.client
                    .post(self.url("/auth/v1/token?grant_type=password"))
                    .header("apikey", &self.anon)
                    .bearer_auth(&self.anon)
                    .json(&json!({"email": email, "password": self.password})),
                "could not sign in QA account",
            )
            .await?;
            let access_token = signed_in
                .get("access_token")
                .and_then(Value::as_str)
                .filter(|token| !token.is_empty())
                .ok_or("invalid QA session response")?
                .to_owned();
            if signed_in
                .get("user")
                .and_then(|user| user.get("id"))
                .and_then(Value::as_str)
                != Some(id.as_str())
            {
                return Err("QA sign-in identity mismatch");
            }
            let mut headers = HeaderMap::new();
            headers.insert(
                "apikey",
                HeaderValue::from_str(&self.anon).map_err(|_| "invalid QA API key")?,
            );
            headers.insert("origin", HeaderValue::from_static(super::target::ORIGIN));
            headers.insert(
                AUTHORIZATION,
                HeaderValue::from_str(&format!("Bearer {access_token}"))
                    .map_err(|_| "invalid QA session token")?,
            );
            Ok(Actor { id, headers })
        }

        pub(super) async fn finish(self) -> Result<(), &'static str> {
            super::cleanup::rows(&self, &self.owned_ids).await?;
            let mut failed = false;
            for id in &self.owned_ids {
                failed |= send_ok(
                    self.service(Method::DELETE, &format!("/auth/v1/admin/users/{id}")),
                    "could not delete QA account",
                )
                .await
                .is_err();
            }
            if failed {
                Err("QA fixture cleanup failed")
            } else {
                Ok(())
            }
        }

        pub(super) fn service(&self, method: Method, path: &str) -> RequestBuilder {
            self.client
                .request(method, self.url(path))
                .header("apikey", &self.service_key)
                .bearer_auth(&self.service_key)
        }

        fn url(&self, path: &str) -> String {
            format!("{}{}", self.base, path.trim_start_matches('/'))
        }
    }
}
#[cfg(test)]
mod loopback {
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
            let boundary =
                multer::parse_boundary(headers["content-type"].to_str().unwrap()).unwrap();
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
        let value =
            match (method.as_str(), path) {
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
                        log.versions.iter().any(|v| v["id"] == payload["version_id"]
                            && v["document_id"] == payload["id"])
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
}
mod samples;
mod target;
use target::Target;

use serde_json::Value;
use std::{env, process::ExitCode};

type Check<T> = Result<T, &'static str>;

fn uuid() -> Check<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| "randomness unavailable")?;
    bytes[6] = (bytes[6] & 15) | 64;
    bytes[8] = (bytes[8] & 63) | 128;
    let n = u128::from_be_bytes(bytes);
    Ok(format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        n >> 96,
        (n >> 80) as u16,
        (n >> 64) as u16,
        (n >> 48) as u16,
        n & 0xffff_ffff_ffff
    ))
}

async fn measure() -> Check<Value> {
    let root = env::current_dir().map_err(|_| "missing working directory")?;
    let target = target::load(&root).await?;
    run_owned(&target).await
}

async fn run_owned(target: &Target) -> Check<Value> {
    let mut fixture = fixture::Fixture::new(target)?;
    let result = exercise::run(&mut fixture, target.sessions).await;
    // Do not publish even a partial report if disposal could not be confirmed.
    fixture.finish().await?;
    result
}

fn passed(report: &Value) -> bool {
    let Some(sessions @ (15 | 25)) = report["sessions"].as_u64() else {
        return false;
    };
    let transfers = exercise::TRANSFERS as u64;
    report["plannedTransfersPerDirection"] == transfers
        && [
            "auth",
            "marketplace",
            "calendar",
            "file_upload",
            "file_download",
        ]
        .into_iter()
        .all(|op| {
            let expected = if op.starts_with("file_") {
                transfers
            } else {
                sessions * exercise::ROUNDS as u64
            };
            let row = &report["operations"][op];
            row["requests"] == expected && row["succeeded"] == expected
        })
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    if env::args_os().len() != 1 {
        eprintln!("Configure QA sessions through LUMINOVIA_QA_LOAD_SESSIONS only.");
        return ExitCode::FAILURE;
    }
    if env::var_os("LUMINOVIA_QA_LOAD_SESSIONS").is_none() {
        println!(
            "QA load exercise disabled. Set LUMINOVIA_QA_LOAD_SESSIONS to 15 or 25 to measure the owned stack."
        );
        return ExitCode::SUCCESS;
    }
    match measure().await {
        Ok(report) => {
            println!("{report:#}");
            if passed(&report) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(_) => {
            eprintln!(
                "QA load exercise did not finish. Check ownership, stack readiness, fixture setup and cleanup locally."
            );
            ExitCode::FAILURE
        }
    }
}

#[test]
fn rejects_partial_reports_and_missing_transfers() {
    use serde_json::json;
    let mut report = json!({"sessions":15,"plannedTransfersPerDirection":6,"operations":{}});
    assert!(!passed(&report));
    for name in [
        "auth",
        "marketplace",
        "calendar",
        "file_upload",
        "file_download",
    ] {
        let count = if name.starts_with("file_") { 6 } else { 45 };
        report["operations"][name] = json!({"requests":count,"succeeded":count});
    }
    assert!(passed(&report));
    report["operations"]["calendar"]["succeeded"] = json!(44);
    assert!(!passed(&report));
    report["operations"]["calendar"]["succeeded"] = json!(45);
    report["operations"]["file_download"] = json!({"requests":5,"succeeded":5});
    assert!(!passed(&report));
}
