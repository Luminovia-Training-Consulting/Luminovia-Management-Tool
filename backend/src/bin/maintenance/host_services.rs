use std::time::Duration;

use serde::Deserialize;

use super::preflight::docker;

pub(super) const BACKEND: &str = "luminovia-supabase";
pub(super) const WEB: &str = "luminovia-portal";
const WRITERS: [&str; 6] = ["auth", "rest", "realtime", "storage", "api-gw", "functions"];
const FUNCTIONS: &str = "functions";
const OWNERSHIP: &str = "recovery_container_ownership_mismatch";
const STOPPED: &str = "recovery_requires_stopped_backend_writers";
const WEB_STATE: &str = "recovery_requires_running_unpaused_web_services";
const RESUME: &str = "recovery_original_services_resume_failed";
const FIELDS: &str = r#"{"id":{{json .Id}},"project":{{json (index .Config.Labels "com.docker.compose.project")}},"service":{{json (index .Config.Labels "com.docker.compose.service")}},"running":{{json .State.Running}},"paused":{{json .State.Paused}},"health":{{if .State.Health}}{{json .State.Health.Status}}{{else}}null{{end}}}"#;

#[derive(Deserialize)]
struct State {
    id: String,
    project: String,
    service: String,
    running: bool,
    paused: bool,
    health: Option<String>,
}

impl State {
    fn check(
        &self,
        project: &str,
        service: &str,
        expected_id: Option<&str>,
    ) -> Result<(), &'static str> {
        if self.project != project
            || self.service != service
            || self.id.len() != 64
            || !self
                .id
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || expected_id.is_some_and(|id| id != self.id)
        {
            return Err(OWNERSHIP);
        }
        Ok(())
    }

    fn offline(&self) -> bool {
        !self.running && !self.paused
    }

    fn ready(&self) -> bool {
        self.running
            && !self.paused
            && self
                .health
                .as_deref()
                .is_none_or(|status| status == "healthy")
    }
}

async fn inspect(project: &str, service: &str, id: Option<&str>) -> Result<State, &'static str> {
    let name = format!("{project}-{service}-1");
    let raw = docker(
        &[
            "inspect",
            "--type=container",
            "--format",
            FIELDS,
            id.unwrap_or(&name),
        ],
        None,
        15,
    )
    .await?;
    let state: State = serde_json::from_str(&raw).map_err(|_| OWNERSHIP)?;
    state.check(project, service, id)?;
    Ok(state)
}

fn writers(no_edge: bool) -> impl Iterator<Item = &'static str> {
    WRITERS
        .into_iter()
        .filter(move |service| !no_edge || *service != FUNCTIONS)
}

async fn without_edge() -> Result<(), &'static str> {
    // A native checkpoint must not have a stale Edge container, even stopped.
    let project = format!("label=com.docker.compose.project={BACKEND}");
    let service = format!("label=com.docker.compose.service={FUNCTIONS}");
    let exact_name = format!("name=^/{BACKEND}-{FUNCTIONS}-1$");
    for filters in [
        vec!["--filter", project.as_str(), "--filter", service.as_str()],
        vec!["--filter", exact_name.as_str()],
    ] {
        let mut args = vec!["ps", "--all", "--quiet"];
        args.extend(filters);
        if !docker(&args, None, 15).await?.trim().is_empty() {
            return Err("unexpected_edge_container");
        }
    }
    Ok(())
}

pub(super) async fn backup_source(no_edge: bool) -> Result<String, &'static str> {
    stopped(no_edge).await?;
    let db = inspect(BACKEND, "db", None).await?;
    if !db.ready() {
        return Err("update_backup_database_unavailable");
    }
    Ok(db.id)
}

pub(super) async fn stopped(no_edge: bool) -> Result<(), &'static str> {
    if no_edge {
        without_edge().await?;
    }
    for service in writers(no_edge) {
        if !inspect(BACKEND, service, None).await?.offline() {
            return Err(STOPPED);
        }
    }
    Ok(())
}

pub(super) async fn verify_offline(no_edge: bool) -> Result<(), &'static str> {
    stopped(no_edge).await?;
    for (project, service) in [(BACKEND, "db"), (BACKEND, "mailpit"), (WEB, "web")] {
        if !inspect(project, service, None).await?.offline() {
            return Err("recovery_requires_stopped_runtime_services");
        }
    }
    Ok(())
}

pub(super) struct Quiesced {
    web: String,
    db: String,
    mailpit: String,
}

pub(super) async fn quiesce() -> Result<Quiesced, &'static str> {
    let web = inspect(WEB, "web", None).await?;
    if !web.running || web.paused {
        return Err(WEB_STATE);
    }
    let db = inspect(BACKEND, "db", None).await?;
    let mailpit = inspect(BACKEND, "mailpit", None).await?;
    if db.paused || mailpit.paused {
        return Err("recovery_backend_already_paused");
    }
    let token = Quiesced {
        web: web.id,
        db: db.id,
        mailpit: mailpit.id,
    };
    let paused = async {
        docker(&["pause", &token.web], None, 30).await?;
        let web = inspect(WEB, "web", Some(&token.web)).await?;
        if !web.running || !web.paused {
            return Err(WEB_STATE);
        }
        Ok(())
    }
    .await;
    if let Err(failure) = paused {
        restore_web(&token.web).await.map_err(|_| RESUME)?;
        return Err(failure);
    }
    let result = async {
        docker(
            &["stop", "--time", "120", &token.db, &token.mailpit],
            None,
            145,
        )
        .await?;
        for (service, id) in [("db", &token.db), ("mailpit", &token.mailpit)] {
            if !inspect(BACKEND, service, Some(id)).await?.offline() {
                return Err("recovery_backend_quiescence_failed");
            }
        }
        Ok(())
    }
    .await;
    if let Err(failure) = result {
        resume(token).await?;
        return Err(failure);
    }
    Ok(token)
}

async fn restore_backend(db: &str, mailpit: &str) -> Result<(), &'static str> {
    for (service, id) in [("db", db), ("mailpit", mailpit)] {
        match inspect(BACKEND, service, Some(id)).await {
            Ok(state) if !state.running => {
                // Starting one container must not prevent attempting the other.
                let _ = docker(&["start", id], None, 40).await;
            }
            _ => {}
        }
    }
    tokio::time::timeout(Duration::from_secs(120), async {
        loop {
            let db = inspect(BACKEND, "db", Some(db)).await;
            let mailpit = inspect(BACKEND, "mailpit", Some(mailpit)).await;
            if db.is_ok_and(|state| state.ready()) && mailpit.is_ok_and(|state| state.ready()) {
                return;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    })
    .await
    .map_err(|_| RESUME)
}

async fn restore_web(id: &str) -> Result<(), &'static str> {
    let state = inspect(WEB, "web", Some(id)).await?;
    if state.paused {
        docker(&["unpause", id], None, 30).await?;
    }
    let state = inspect(WEB, "web", Some(id)).await?;
    if !state.running || state.paused {
        return Err(RESUME);
    }
    Ok(())
}

pub(super) async fn resume(token: Quiesced) -> Result<(), &'static str> {
    let backend = restore_backend(&token.db, &token.mailpit).await;
    let web = restore_web(&token.web).await;
    backend.and(web).map_err(|_| RESUME)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> State {
        State {
            id: "a".repeat(64),
            project: BACKEND.into(),
            service: "db".into(),
            running: true,
            paused: false,
            health: Some("healthy".into()),
        }
    }

    #[test]
    fn checks_compose_labels_and_pinned_container_id() {
        let mut state = state();
        assert!(state.check(BACKEND, "db", Some(&"a".repeat(64))).is_ok());
        assert_eq!(
            state.check(BACKEND, "db", Some(&"b".repeat(64))),
            Err(OWNERSHIP)
        );
        assert_eq!(state.check(WEB, "db", None), Err(OWNERSHIP));
        state.service = "auth".into();
        assert_eq!(state.check(BACKEND, "db", None), Err(OWNERSHIP));
    }

    #[test]
    fn paused_and_starting_are_distinct_from_ready_and_stopped() {
        let mut state = state();
        assert!(state.ready());
        state.health = Some("starting".into());
        assert!(!state.ready());
        state.paused = true;
        assert!(!state.offline());
        state.running = false;
        assert!(!state.offline());
        state.paused = false;
        assert!(state.offline());
        assert_eq!(writers(false).count(), 6);
        assert!(writers(true).all(|service| service != FUNCTIONS));
    }

    #[test]
    fn writer_set_is_fixed_and_functions_is_edge_only() {
        assert_eq!(
            writers(true).collect::<Vec<_>>(),
            ["auth", "rest", "realtime", "storage", "api-gw"]
        );
        assert_eq!(
            writers(false).collect::<Vec<_>>(),
            ["auth", "rest", "realtime", "storage", "api-gw", "functions"]
        );
        for invalid in ["", "false", "true", "false\ntrue", "{}"] {
            assert!(serde_json::from_str::<State>(invalid).is_err());
        }
    }
}
