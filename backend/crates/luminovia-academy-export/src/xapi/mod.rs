//! Operator-only LRS delivery. Neither command requires database access.
//! Never print credential-bearing URLs, archives or upstream error bodies.
mod delivery {
    use super::*;
    use base64::{Engine, engine::general_purpose::STANDARD};
    use std::time::Duration;

    const RETRYABLE: [u16; 6] = [408, 429, 500, 502, 503, 504];
    const MAX_RESPONSE_BYTES: usize = 8 * 1024;

    pub(super) struct Lrs {
        pub(super) endpoint: Url,
        pub(super) username: String,
        password: String,
        client: Client,
    }

    #[derive(Serialize)]
    pub(super) struct Receipt {
        pub submitted: u64,
        pub retries: u64,
        pub pending: u64,
        pub failure: Value,
    }

    impl Lrs {
        pub(super) fn load() -> Result<Self> {
            let endpoint = super::service(&super::env("LMS_XAPI_LRS_ENDPOINT")?)?;
            let username = super::env("LMS_XAPI_LRS_USERNAME")?;
            let password = super::env("LMS_XAPI_LRS_PASSWORD")?;
            if username.contains(':') {
                return Err(());
            }
            let client = super::client(10)?;
            Ok(Self {
                endpoint,
                username,
                password,
                client,
            })
        }

        pub(super) async fn send(&self, archive: &Value) -> Result<Receipt> {
            super::profile::validate(archive)?;
            let statements = archive
                .get("statements")
                .and_then(Value::as_array)
                .ok_or(())?;

            let version = archive
                .get("xapi_version")
                .and_then(Value::as_str)
                .ok_or(())?;
            let mut target = self.endpoint.clone();
            let path = format!("{}/statements", target.path().trim_end_matches('/'));
            target.set_path(&path);
            let authorization = format!(
                "Basic {}",
                STANDARD.encode(format!("{}:{}", self.username, self.password))
            );
            let mut submitted = 0u64;
            let mut retries = 0u64;
            for statement in statements {
                let id = statement.get("id").and_then(Value::as_str).ok_or(())?;
                let body = serde_json::to_vec(statement).map_err(|_| ())?;
                let mut success = false;
                for attempt in 0..3 {
                    let response = self
                        .client
                        .put(target.clone())
                        .query(&[("statementId", id)])
                        .header("Authorization", &authorization)
                        .header("Content-Type", "application/json")
                        .header("X-Experience-API-Version", version)
                        .body(body.clone())
                        .send()
                        .await;
                    let (status, retry_after) = match response {
                        Ok(mut r) => {
                            let status = r.status().as_u16();
                            let after = r
                                .headers()
                                .get("retry-after")
                                .and_then(|h| h.to_str().ok())
                                .and_then(|s| s.parse::<u64>().ok());
                            // Drain small response bodies so HTTP keep-alive connections can be reused.
                            // For oversized bodies, dropping the response closes/cancels the stream.
                            let mut size = 0usize;
                            while let Ok(Some(chunk)) = r.chunk().await {
                                size = size.saturating_add(chunk.len());
                                if size > MAX_RESPONSE_BYTES {
                                    break;
                                }
                            }
                            // Only the status controls retry. A long response body
                            // must never turn a permanent rejection into a retry.
                            (status, after)
                        }
                        Err(_) => (0, None),
                    };
                    if status == 204 {
                        submitted += 1;
                        success = true;
                        break;
                    }
                    if attempt == 2 || (status != 0 && !RETRYABLE.contains(&status)) {
                        return Ok(Receipt {
                            submitted,
                            retries,
                            pending: (statements.len() as u64) - submitted,
                            failure: if status == 0 {
                                json!("transport")
                            } else {
                                json!(status)
                            },
                        });
                    }
                    retries += 1;
                    let backoff = 250u64.saturating_mul(1u64 << attempt);
                    tokio::time::sleep(Duration::from_millis(
                        retry_after
                            .unwrap_or(0)
                            .saturating_mul(1000)
                            .max(backoff)
                            .min(5000),
                    ))
                    .await;
                }
                if !success {
                    return Err(());
                }
            }
            Ok(Receipt {
                submitted,
                retries,
                pending: 0,
                failure: Value::Null,
            })
        }
    }
}
mod portal {
    use super::*;
    use luminovia_domain::api_key_prefix;
    use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};

    pub(super) struct Portal {
        pub(super) base: Url,
        pub(super) principal: String,
        token: String,
        client: Client,
    }

    impl Portal {
        pub(super) async fn login() -> Result<Self> {
            let portal = service(&env("LMS_XAPI_PORTAL_URL")?)?;
            if portal.scheme() != "https" || !matches!(portal.path(), "/backend" | "/backend/") {
                return Err(());
            }
            for key in ["PORTAL_RUST_STORAGE_ONLY", "PORTAL_RUST_EDGE_USERS"] {
                if std::env::var_os(key).is_some() && !flag(key)? {
                    return Err(());
                }
            }
            for key in ["PORTAL_APP_ORIGIN", "SUPABASE_PUBLIC_URL"] {
                if std::env::var_os(key).is_some() {
                    let url = service(&env(key)?)?;
                    if url.origin() != portal.origin()
                        || (if key == "PORTAL_APP_ORIGIN" {
                            url.path() != "/"
                        } else {
                            !matches!(url.path(), "/backend" | "/backend/")
                        })
                    {
                        return Err(());
                    }
                }
            }
            let key = env("LMS_XAPI_PORTAL_PUBLISHABLE_KEY")?;
            if key.len() > 512
                || !key.strip_prefix("sb_publishable_").is_some_and(|s| {
                    !s.is_empty()
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                })
            {
                return Err(());
            }
            let email = env("LMS_XAPI_PORTAL_EMAIL")?;
            let password = env("LMS_XAPI_PORTAL_PASSWORD")?;
            let client = client(15)?;
            let mut auth = portal.clone();
            auth.set_path("/backend/auth/v1/token");
            auth.set_query(Some("grant_type=password"));
            let response = client
                .post(auth)
                .header("apikey", &key)
                .header(CONTENT_TYPE, "application/json")
                .json(&json!({"email":email,"password":password}))
                .send()
                .await
                .map_err(|_| ())?;
            if !response.status().is_success() {
                return Err(());
            }
            let value: Value = bounded(response, 64 * 1024).await?;

            let token = value
                .get("access_token")
                .and_then(Value::as_str)
                .filter(|s| {
                    !s.starts_with(api_key_prefix::SECRET)
                        && !s.is_empty()
                        && s.len() <= 16_384
                        && !s
                            .bytes()
                            .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
                })
                .ok_or(())?
                .to_owned();
            let principal = value
                .pointer("/user/id")
                .and_then(Value::as_str)
                .filter(|s| uuid(s))
                .ok_or(())?
                .to_owned();
            Ok(Self {
                base: portal,
                principal,
                token,
                client,
            })
        }

        pub(super) async fn export(
            &self,
            id: &str,
            from: &str,
            until: &str,
        ) -> Result<Option<Value>> {
            if !uuid(id) {
                return Err(());
            }
            millis(from)?;
            millis(until)?;
            let value = self
                .rpc(
                    "course_xapi_statements",
                    json!({"p_run_id":id,"p_from":from,"p_until":until}),
                    8 * 1024 * 1024,
                )
                .await?;
            Ok(value)
        }

        pub(super) async fn monitor(&self, report: &super::windows::Report) -> Result<()> {
            let failure = if report.failure.is_number() || report.failure == "transport" {
                json!("delivery")
            } else {
                report.failure.clone()
            };
            let value=self.rpc("report_course_xapi_delivery",json!({
            "p_run_id":report.course,"p_through":report.through,"p_submitted":report.submitted,
            "p_retries":report.retries,"p_failure":failure
        }),4096).await?;
            if value == Some(Value::Bool(true)) {
                Ok(())
            } else {
                Err(())
            }
        }

        async fn rpc(&self, name: &str, args: Value, limit: usize) -> Result<Option<Value>> {
            if !matches!(
                name,
                "course_xapi_statements" | "report_course_xapi_delivery"
            ) {
                return Err(());
            }
            let mut url = self.base.clone();
            url.set_path(&format!("/backend/rest/v1/rpc/{name}"));
            let res = self
                .client
                .post(url)
                .header(AUTHORIZATION, format!("Bearer {}", self.token))
                .header(CONTENT_TYPE, "application/json")
                .json(&args)
                .send()
                .await
                .map_err(|_| ())?;
            let ok = res.status().is_success();
            let value = bounded(res, limit).await?;
            if ok {
                Ok(Some(value))
            } else if name == "course_xapi_statements" && value["code"] == "54000" {
                Ok(None)
            } else {
                Err(())
            }
        }
    }

    async fn bounded(response: reqwest::Response, limit: usize) -> Result<Value> {
        if response.content_length().is_some_and(|n| n > limit as u64) {
            return Err(());
        }
        let mut r = response;
        let mut bytes = Vec::new();
        while let Some(chunk) = r.chunk().await.map_err(|_| ())? {
            if bytes.len().saturating_add(chunk.len()) > limit {
                return Err(());
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).map_err(|_| ())
    }
}
mod profile {
    use super::*;
    use luminovia_domain::hex::is_lower_hex;
    use std::collections::BTreeSet;

    fn exact(v: &Value, keys: &[&str]) -> bool {
        v.as_object()
            .is_some_and(|m| m.len() == keys.len() && keys.iter().all(|k| m.contains_key(*k)))
    }
    fn text<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
        v.get(k)?.as_str()
    }
    fn num(v: &Value) -> Option<f64> {
        v.as_f64().filter(|n| n.is_finite())
    }
    fn activity_id(value: &Value, kind: &str) -> bool {
        let Some(id) = text(value, "id")
            .and_then(|s| s.strip_prefix("https://luminovia.org/xapi/activities/course/"))
        else {
            return false;
        };
        let positive =
            |s: &str| !s.is_empty() && !s.starts_with('0') && s.bytes().all(|c| c.is_ascii_digit());
        let mut path = id.split('/');
        if !path.next().is_some_and(|s| is_lower_hex(s, 64)) {
            return false;
        }
        let valid = match kind {
            "attempted" => path.next() == Some("quiz") && path.next().is_some_and(positive),
            "answered" => {
                path.next() == Some("quiz")
                    && path.next().is_some_and(positive)
                    && path.next() == Some("h5p")
                    && path
                        .next()
                        .is_some_and(|s| positive(s) && s.parse::<u8>().is_ok_and(|n| n <= 20))
            }
            "completed" => match path.next() {
                None => true,
                Some("h5p" | "scorm") => path.next().is_some_and(|s| is_lower_hex(s, 64)),
                _ => false,
            },
            "scored" => match path.next() {
                Some("weighted-grade") => true,
                Some("text-exam") => path.next().is_some_and(positive),
                _ => false,
            },
            _ => false,
        };
        valid && path.next().is_none()
    }
    fn activity(v: &Value, kind: &str) -> bool {
        exact(v, &["objectType", "id"])
            && text(v, "objectType") == Some("Activity")
            && activity_id(v, kind)
    }
    fn score(v: &Value, integer: bool) -> bool {
        if !exact(v, &["scaled", "raw", "min", "max"])
            || v.get("min").and_then(Value::as_i64) != Some(0)
            || v.get("max").and_then(Value::as_i64) != Some(100)
        {
            return false;
        }
        let (Some(s), Some(r)) = (num(&v["scaled"]), num(&v["raw"])) else {
            return false;
        };
        (0.0..=1.0).contains(&s) && (0.0..=100.0).contains(&r) && (!integer || r.fract() == 0.0)
    }
    fn scored(v: &Value, integer: bool) -> bool {
        exact(v, &["score", "success"]) && score(&v["score"], integer) && v["success"].is_boolean()
    }
    fn actor(v: &Value) -> bool {
        exact(v, &["objectType", "account"])
            && text(v, "objectType") == Some("Agent")
            && exact(&v["account"], &["homePage", "name"])
            && text(&v["account"], "homePage") == Some("https://luminovia.org")
            && text(&v["account"], "name").is_some_and(|s| {
                s.len() == 64
                    && s.bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            })
    }
    fn statement(v: &Value) -> bool {
        if !text(v, "id").is_some_and(uuid)
            || !text(v, "timestamp").is_some_and(|s| millis(s).is_ok())
            || !actor(&v["actor"])
            || !exact(&v["verb"], &["id"])
        {
            return false;
        }
        let Some(verb) = text(&v["verb"], "id") else {
            return false;
        };
        match verb {
            "http://adlnet.gov/expapi/verbs/attempted" => {
                exact(v, &["id", "timestamp", "actor", "verb", "object", "result"])
                    && activity(&v["object"], "attempted")
                    && scored(&v["result"], true)
            }
            "http://adlnet.gov/expapi/verbs/answered" => {
                let o = &v["object"];
                let d = &o["definition"];
                let choices = d["choices"].as_array();
                exact(
                    v,
                    &[
                        "id",
                        "timestamp",
                        "actor",
                        "verb",
                        "object",
                        "result",
                        "context",
                    ],
                ) && o.as_object().is_some_and(|m| {
                    m.len() == 3
                        && m.contains_key("objectType")
                        && m.contains_key("id")
                        && m.contains_key("definition")
                }) && text(o, "objectType") == Some("Activity")
                    && activity_id(o, "answered")
                    && exact(d, &["type", "interactionType", "choices"])
                    && text(d, "type")
                        == Some("http://adlnet.gov/expapi/activities/cmi.interaction")
                    && text(d, "interactionType") == Some("choice")
                    && choices.is_some_and(|a| {
                        (2..=6).contains(&a.len())
                            && a.iter()
                                .all(|c| exact(c, &["id"]) && text(c, "id").is_some_and(choice))
                    })
                    && exact(&v["result"], &["completion", "response", "success"])
                    && v["result"]["completion"] == true
                    && v["result"]["success"].is_boolean()
                    && text(&v["result"], "response").is_some_and(choice)
                    && exact(&v["context"], &["contextActivities"])
                    && exact(&v["context"]["contextActivities"], &["parent"])
                    && v["context"]["contextActivities"]["parent"]
                        .as_array()
                        .is_some_and(|a| a.len() == 1 && activity(&a[0], "attempted"))
            }
            "http://adlnet.gov/expapi/verbs/completed" => {
                exact(v, &["id", "timestamp", "actor", "verb", "object", "result"])
                    && activity(&v["object"], "completed")
                    && exact(&v["result"], &["completion"])
                    && v["result"]["completion"] == true
            }
            "http://adlnet.gov/expapi/verbs/scored" => {
                exact(v, &["id", "timestamp", "actor", "verb", "object", "result"])
                    && activity(&v["object"], "scored")
                    && scored(&v["result"], false)
            }
            "http://adlnet.gov/expapi/verbs/voided" => {
                exact(v, &["id", "timestamp", "actor", "verb", "object"])
                    && exact(&v["object"], &["objectType", "id"])
                    && text(&v["object"], "objectType") == Some("StatementRef")
                    && text(&v["object"], "id").is_some_and(uuid)
            }
            _ => false,
        }
    }
    fn choice(s: &str) -> bool {
        matches!(
            s,
            "choice-1" | "choice-2" | "choice-3" | "choice-4" | "choice-5" | "choice-6"
        )
    }

    pub(super) fn validate(archive: &Value) -> Result<()> {
        if !exact(archive, &["profile", "xapi_version", "statements"])
            || text(archive, "profile") != Some("luminovia-lms-1")
            || text(archive, "xapi_version") != Some("1.0.3")
        {
            return Err(());
        }
        let rows = archive["statements"].as_array().ok_or(())?;
        if rows.len() > 2000 {
            return Err(());
        }
        let mut ids = BTreeSet::new();
        for row in rows {
            if !statement(row) || !ids.insert(text(row, "id").ok_or(())?) {
                return Err(());
            }
        }
        Ok(())
    }
}
mod state {
    use super::*;
    use serde::de::{MapAccess, Visitor};
    use std::fmt;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::{
        collections::BTreeMap,
        fs::{self, OpenOptions},
        io::Write,
        os::unix::fs::OpenOptionsExt,
    };

    const MAX_CONFIG: usize = 64 * 1024;
    const MAX_STATE: usize = 4 * 1024 * 1024;
    const HOUR: i64 = 3_600_000;
    const DAY: i64 = 24 * HOUR;
    const MAX_RANGES: usize = 28;
    static TEMP_ID: AtomicU64 = AtomicU64::new(0);

    #[derive(Clone, Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    pub(super) struct Course {
        pub id: String,
        pub from: String,
    }

    #[derive(Clone, Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    pub(super) struct Pending {
        pub configured_start: String,
        pub anchor: String,
        pub ranges: Vec<(i64, i64)>,
    }

    #[derive(Clone, Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    pub(super) struct Checkpoint {
        pub version: u8,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub destination: Option<String>,
        #[serde(deserialize_with = "unique_map")]
        pub courses: BTreeMap<String, String>,
        #[serde(
            skip_serializing_if = "BTreeMap::is_empty",
            default,
            deserialize_with = "unique_map"
        )]
        pub pending: BTreeMap<String, Pending>,
    }

    fn unique_map<'de, D, T>(deserializer: D) -> std::result::Result<BTreeMap<String, T>, D::Error>
    where
        D: serde::Deserializer<'de>,
        T: Deserialize<'de>,
    {
        struct V<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for V<T> {
            type Value = BTreeMap<String, T>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("an object with unique keys")
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                let mut out = BTreeMap::new();
                while let Some((k, v)) = map.next_entry()? {
                    if out.insert(k, v).is_some() {
                        return Err(serde::de::Error::custom("duplicate key"));
                    }
                }
                Ok(out)
            }
        }
        deserializer.deserialize_map(V(std::marker::PhantomData))
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct CourseList {
        courses: Vec<Course>,
    }

    pub(super) fn courses(path: &Path) -> Result<Vec<Course>> {
        let bytes = read(path, MAX_CONFIG)?;
        let parsed: CourseList = serde_json::from_slice(&bytes).map_err(|_| ())?;
        if parsed.courses.is_empty() || parsed.courses.len() > 32 {
            return Err(());
        }
        let mut ids = std::collections::BTreeSet::new();
        for c in &parsed.courses {
            if !uuid(&c.id) || !ids.insert(&c.id) {
                return Err(());
            }
            millis(&c.from)?;
        }
        Ok(parsed.courses)
    }

    pub(super) fn load(path: &Path) -> Result<Checkpoint> {
        let bytes = match read(path, MAX_STATE) {
            Ok(bytes) => bytes,
            Err(())
                if fs::symlink_metadata(path)
                    .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
            {
                return Ok(Checkpoint {
                    version: 1,
                    destination: None,
                    courses: BTreeMap::new(),
                    pending: BTreeMap::new(),
                });
            }
            Err(()) => return Err(()),
        };
        let state: Checkpoint = serde_json::from_slice(&bytes).map_err(|_| ())?;
        validate(&state)?;
        Ok(state)
    }

    fn validate(state: &Checkpoint) -> Result<()> {
        if state.version != 1
            || state.destination.as_ref().is_some_and(|s| {
                s.len() != 64
                    || !s
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            })
        {
            return Err(());
        }
        for (id, at) in &state.courses {
            if !uuid(id) {
                return Err(());
            }
            millis(at)?;
        }
        for (id, p) in &state.pending {
            if !uuid(id) || p.ranges.is_empty() || p.ranges.len() > MAX_RANGES {
                return Err(());
            }
            let start = millis(&p.configured_start)?;
            let anchor = millis(&p.anchor)?;
            let lower_bound = start.max(anchor.saturating_sub(HOUR));
            let upper_bound = anchor.checked_add(DAY).ok_or(())?;
            let mut prev = None;
            for (lo, hi) in &p.ranges {
                if lo >= hi
                    || *lo < lower_bound
                    || *hi > upper_bound
                    || prev.is_some_and(|n| n != *lo)
                {
                    return Err(());
                }
                prev = Some(*hi);
            }
            if start > anchor || p.ranges.last().is_none_or(|(_, hi)| *hi <= anchor) {
                return Err(());
            }
        }
        Ok(())
    }

    pub(super) fn save(path: &Path, state: &Checkpoint) -> Result<()> {
        validate(state)?;
        let encoded = serde_json::to_vec(state).map_err(|_| ())?;
        if encoded.len() >= MAX_STATE {
            return Err(());
        }
        if fs::symlink_metadata(path).is_ok_and(|m| !m.is_file() || m.file_type().is_symlink()) {
            return Err(());
        }
        let (tmp, mut file) = loop {
            let id = TEMP_ID.fetch_add(1, Ordering::Relaxed);
            let tmp = path.with_extension(format!("xapi-{}-{id}.tmp", std::process::id()));
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
                .open(&tmp)
            {
                Ok(file) => break (tmp, file),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => return Err(()),
            }
        };
        let result = (|| -> Result<()> {
            file.write_all(&encoded).map_err(|_| ())?;
            file.write_all(b"\n").map_err(|_| ())?;
            file.sync_all().map_err(|_| ())?;
            fs::rename(&tmp, path).map_err(|_| ())?;
            if let Some(parent) = path.parent() {
                fs::File::open(if parent.as_os_str().is_empty() {
                    Path::new(".")
                } else {
                    parent
                })
                .and_then(|f| f.sync_all())
                .map_err(|_| ())?;
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result
    }
}
mod windows {
    //! Bounded, resumable per-course xAPI export windows.
    use super::*;

    const HOUR: i64 = 3_600_000;
    const DAY: i64 = 24 * HOUR;
    const BUDGET: usize = 12;

    #[derive(Serialize)]
    pub(super) struct Report {
        pub(super) course: String,
        pub(super) through: String,
        pub(super) submitted: u64,
        pub(super) retries: u64,
        pub(super) failure: Value,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        pub(super) monitor_failed: bool,
    }

    pub(super) async fn dispatch(
        courses: &[super::state::Course],
        state: &mut super::state::Checkpoint,
        path: &Path,
        portal: &super::portal::Portal,
        lrs: &super::delivery::Lrs,
        now: i64,
    ) -> Result<Vec<Report>> {
        let latest = now.saturating_sub(5 * 60_000);
        let mut reports = Vec::with_capacity(courses.len());
        for course in courses {
            let configured = millis(&course.from)?;
            let previous = millis(state.courses.get(&course.id).unwrap_or(&course.from))?;
            let mut next = configured.max(previous);
            let mut remaining = BUDGET;
            let mut report = Report {
                course: course.id.clone(),
                through: iso(next)?,
                submitted: 0,
                retries: 0,
                failure: Value::Null,
                monitor_failed: false,
            };
            while next < latest && remaining > 0 {
                let anchor = iso(next)?;
                let configured_start = iso(configured)?;
                let resume = state
                    .pending
                    .get(&course.id)
                    .filter(|p| p.anchor == anchor && p.configured_start == configured_start)
                    .map(|p| p.ranges.clone());
                let mut pending = resume.unwrap_or_else(|| {
                    vec![(configured.max(next - HOUR), (next + DAY).min(latest))]
                });
                if pending.is_empty() {
                    break;
                }
                let until = pending.last().map(|r| r.1).unwrap_or(next);
                if until > latest {
                    break;
                }
                let initial_start = pending[0].0;
                while !pending.is_empty() && remaining > 0 {
                    remaining -= 1;
                    let (lower, upper) = pending[0];
                    let later = pending[1..].to_vec();
                    match portal.export(&course.id, &iso(lower)?, &iso(upper)?).await {
                        Ok(None) => {
                            let midpoint = lower + (upper - lower) / 2;
                            if midpoint == lower {
                                report.failure = json!("window_too_dense");
                                break;
                            }
                            pending = vec![(lower, midpoint), (midpoint, upper)];
                            pending.extend(later);
                        }
                        Err(_) => {
                            report.failure = json!("export_or_checkpoint");
                            break;
                        }
                        Ok(Some(archive)) => match lrs.send(&archive).await {
                            Err(_) => {
                                report.failure = json!("export_or_checkpoint");
                                break;
                            }
                            Ok(receipt) => {
                                report.submitted += receipt.submitted;
                                report.retries += receipt.retries;
                                if !receipt.failure.is_null() {
                                    report.failure = receipt.failure;
                                    break;
                                }
                                pending = later;
                            }
                        },
                    }
                }
                if !pending.is_empty() {
                    if report.failure.is_null() || pending[0].0 > initial_start {
                        let mut next_state = state.clone();
                        next_state.pending.insert(
                            course.id.clone(),
                            super::state::Pending {
                                configured_start,
                                anchor,
                                ranges: pending,
                            },
                        );
                        if super::state::save(path, &next_state).is_err() {
                            report.failure = json!("export_or_checkpoint");
                            break;
                        }
                        *state = next_state;
                    }
                    if report.failure.is_null() {
                        report.failure = json!("window_budget");
                    }
                    break;
                }
                let completed = iso(until)?;
                let mut next_state = state.clone();
                next_state
                    .courses
                    .insert(course.id.clone(), completed.clone());
                next_state.pending.remove(&course.id);
                if super::state::save(path, &next_state).is_err() {
                    report.failure = json!("export_or_checkpoint");
                    break;
                }
                *state = next_state;
                report.through = completed;
                next = until;
            }
            reports.push(report);
        }
        Ok(reports)
    }
}
use jiff::Timestamp;
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    path::Path,
    time::Duration,
};

type Result<T> = std::result::Result<T, ()>;
fn env(key: &str) -> Result<String> {
    std::env::var(key).ok().filter(|s| !s.is_empty()).ok_or(())
}
fn flag(name: &str) -> Result<bool> {
    match std::env::var(name) {
        Err(std::env::VarError::NotPresent) => Ok(false),
        Ok(value) if value == "0" => Ok(false),
        Ok(value) if value == "1" => Ok(true),
        _ => Err(()),
    }
}
fn client(seconds: u64) -> Result<Client> {
    Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(seconds))
        .build()
        .map_err(|_| ())
}
fn service(value: &str) -> Result<Url> {
    let url = Url::parse(value).map_err(|_| ())?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.host_str().is_none()
        || !(url.scheme() == "https"
            || (url.scheme() == "http"
                && matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"))))
    {
        return Err(());
    }
    Ok(url)
}
fn uuid(s: &str) -> bool {
    s.parse::<luminovia_domain::identifiers::UserId>().is_ok()
        && ((matches!(s.as_bytes()[14], b'1'..=b'8')
            && matches!(
                s.as_bytes()[19].to_ascii_lowercase(),
                b'8' | b'9' | b'a' | b'b'
            ))
            || s == "00000000-0000-0000-0000-000000000000"
            || s.eq_ignore_ascii_case("ffffffff-ffff-ffff-ffff-ffffffffffff"))
}
fn millis(text: &str) -> Result<i64> {
    if !text.is_ascii()
        || text.as_bytes().get(10) != Some(&b'T')
        || text.contains('[')
        || !(text.ends_with('Z')
            || text.len() >= 22
                && matches!(text.as_bytes()[text.len() - 6], b'+' | b'-')
                && text.as_bytes()[text.len() - 3] == b':')
    {
        return Err(());
    }
    text.parse::<Timestamp>()
        .map(|t| t.as_millisecond())
        .map_err(|_| ())
}
fn iso(millis: i64) -> Result<String> {
    Timestamp::from_millisecond(millis)
        .map(|t| format!("{t:.3}"))
        .map_err(|_| ())
}
fn read(path: &Path, max: usize) -> Result<Vec<u8>> {
    let mut options = std::fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.read(true).open(path).map_err(|_| ())?;
    let meta = file.metadata().map_err(|_| ())?;
    if !meta.is_file() || meta.len() > max as u64 {
        return Err(());
    }
    let mut data = Vec::new();
    file.take(max as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|_| ())?;
    if data.len() != meta.len() as usize {
        return Err(());
    }
    Ok(data)
}
fn report(value: &impl Serialize) -> Result<()> {
    let mut out = std::io::stdout().lock();
    serde_json::to_writer(&mut out, value).map_err(|_| ())?;
    out.write_all(b"\n").map_err(|_| ())
}
pub async fn deliver(path: &Path) -> std::result::Result<(), &'static str> {
    deliver_inner(path)
        .await
        .map_err(|()| "xAPI delivery incomplete")
}
async fn deliver_inner(path: &Path) -> Result<()> {
    let archive = serde_json::from_slice(&read(path, 4 * 1024 * 1024)?).map_err(|_| ())?;
    let receipt = delivery::Lrs::load()?.send(&archive).await?;
    report(&receipt)?;
    receipt.failure.is_null().then_some(()).ok_or(())
}
pub async fn dispatch(config: &Path, path: &Path) -> std::result::Result<(), &'static str> {
    dispatch_inner(config, path)
        .await
        .map_err(|()| "xAPI dispatch incomplete")
}
async fn dispatch_inner(config: &Path, path: &Path) -> Result<()> {
    let parent = path.parent().ok_or(())?;
    let directory = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    if directory
        .canonicalize()
        .map_err(|_| ())?
        .join(path.file_name().ok_or(())?)
        == config.canonicalize().map_err(|_| ())?
    {
        return Err(());
    }
    let courses = state::courses(config)?;
    let mut state = state::load(path)?;
    let monitor = flag("LMS_XAPI_MONITOR")?;
    let lrs = delivery::Lrs::load()?;
    let portal = portal::Portal::login().await?;
    let binding = serde_json::to_vec(&[
        portal.base.as_str().trim_end_matches('/'),
        &portal.principal,
        lrs.endpoint.as_str().trim_end_matches('/'),
        &lrs.username,
    ])
    .map_err(|_| ())?;
    let destination = luminovia_domain::hex::encode_lower(&Sha256::digest(&binding));
    if state
        .destination
        .as_ref()
        .is_some_and(|old| old != &destination)
    {
        return Err(());
    }
    let adopt =
        state.destination.is_none() && (!state.courses.is_empty() || !state.pending.is_empty());
    state.destination = Some(destination);
    if adopt {
        if !flag("LMS_XAPI_ADOPT_LEGACY_CHECKPOINT")? {
            return Err(());
        }
        state::save(path, &state)?;
    }
    let mut reports = windows::dispatch(
        &courses,
        &mut state,
        path,
        &portal,
        &lrs,
        Timestamp::now().as_millisecond(),
    )
    .await?;
    if monitor {
        for row in &mut reports {
            row.monitor_failed = portal.monitor(row).await.is_err();
        }
    }
    report(&reports)?;
    reports
        .iter()
        .all(|r| r.failure.is_null() && !r.monitor_failed)
        .then_some(())
        .ok_or(())
}
