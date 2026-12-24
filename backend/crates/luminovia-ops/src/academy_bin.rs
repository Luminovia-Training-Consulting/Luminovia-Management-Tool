//! Local operator. Only --check-public performs public HTTP probes. No listener, HTTP parameters, DSN or credential
//! arguments. A single signed command and its receipt travel over private pipes.
#[cfg(target_os = "linux")]
use crate::academy_exchange;
use crate::academy_export;
mod academy_health {
    //! Offline Academy monitor. No database or Docker credentials enter this process.
    mod inventory {
        use serde_json::{Value, json};

        pub(super) fn evaluate(input: &Value) -> Option<Value> {
            // A retired monitor may still send false. No caller can opt out of
            // verifying the operator's quota states or supply historical SQL facts.
            if input.get("legacy_facts").is_some_and(|flag| flag != false) {
                return None;
            }
            let limits = input.get("limits")?;
            let expected = input.get("expected")?;
            let current = input.get("current").filter(|v| !v.is_null());
            let mut quotas = json!({
                "seats": {"state":"unavailable","used":null,"limit":limits.get("seat_count")?.as_u64()?},
                "storage": {"state":"unavailable","used":null,"limit":limits.get("storage_bytes")?.as_u64()?},
                "api_requests_per_minute": limits.get("api_requests_per_minute")?
            });
            let mut database =
                json!({"state":"unavailable", "migration_ledger":null, "course_access":null});
            if input["target_mismatch"] == true {
                database["state"] = json!("target_mismatch");
            } else if let Some(c) = current {
                let native = c.get("native_inventory")?.as_object()?;
                let ledger_state = native.get("ledger")?;
                let license = c.get("licence_status")?.as_str()?;
                let license = if license == "scheduled" {
                    "not-yet-valid"
                } else {
                    license
                };
                if c.get("installation_id")? != expected.get("installation_id")?
                    || c.get("edition")? != expected.get("edition")?
                    || c.get("release_commit")? != expected.get("release_commit")?
                    || license != input.get("licence_status")?.as_str()?
                {
                    database["state"] = json!("target_mismatch");
                    return Some(json!({"database":database,"quotas":quotas}));
                }
                let ledger = c.get("migration_ledger").filter(|v| !v.is_null());
                let complete = ledger
                    .and_then(|l| l.get("count").and_then(Value::as_u64))
                    .is_some_and(|n| n > 0 && n <= 9_007_199_254_740_991)
                    && ledger
                        .and_then(|l| l.get("last_version").and_then(Value::as_str))
                        .is_some_and(|s| s.len() == 14 && s.bytes().all(|b| b.is_ascii_digit()));
                // A null native ledger means the installed sources must match
                // the release-specific inventory. Native quota evidence remains mandatory.
                let state = match ledger_state {
                    Value::Null => {
                        let exp = input.get("expected_ledger")?;
                        if !complete {
                            "missing_ledger"
                        } else if ["count", "last_version", "sha256"]
                            .iter()
                            .all(|field| c["migration_ledger"][*field] == exp[*field])
                            && exp["sha256"]
                                .as_str()
                                .is_some_and(luminovia_domain::upload_policy::canonical_sha256)
                        {
                            "verified"
                        } else {
                            "ledger_mismatch"
                        }
                    }
                    Value::String(s)
                        if (s == "verified"
                            && complete
                            && c["migration_ledger"]["sha256"].as_str().is_some_and(
                                luminovia_domain::upload_policy::canonical_sha256,
                            ))
                            || matches!(s.as_str(), "missing_ledger" | "ledger_mismatch") =>
                    {
                        s.as_str()
                    }
                    _ => return None,
                };
                let usage = c.get("quota_usage")?;
                for (field, key) in [
                    ("seats", "occupied_seats"),
                    ("storage", "used_storage_bytes"),
                ] {
                    let used = usage.get(key)?.as_i64()?;
                    let limit = quotas[field]["limit"].as_i64()?;
                    if !(0..=9_007_199_254_740_991).contains(&used) || limit <= 0 {
                        return None;
                    }
                    let state = crate::academy_operator::quota_state(used, limit);
                    if native.get(field)?.as_str()? != state {
                        return None;
                    }
                    quotas[field]["state"] = json!(state);
                    quotas[field]["used"] = json!(used);
                }
                let access = c
                    .get("course_access_status")
                    .and_then(Value::as_str)
                    .filter(|s| *s == "active" || *s == "grace");
                database = json!({"state":state,"migration_ledger":if complete {json!({"count":ledger?.get("count")?,"last_version":ledger?.get("last_version")?})} else {Value::Null},"course_access":access});
            }
            Some(json!({"database":database,"quotas":quotas}))
        }

        #[cfg(test)]
        mod tests {
            use super::*;

            fn release() -> Value {
                let expected = json!({
                    "installation_id": "9b225490-5319-4b8c-b551-e5ce93a2fafe",
                    "edition": "customer-managed",
                    "release_commit": "a".repeat(40)
                });
                let ledger =
                    json!({"count":785, "last_version":"20261214120000", "sha256":"b".repeat(64)});
                let mut current = expected.clone();
                current["licence_status"] = json!("active");
                current["course_access_status"] = json!("active");
                current["migration_ledger"] = ledger.clone();
                current["native_inventory"] =
                    json!({"ledger":null,"seats":"available","storage":"at_capacity"});
                current["quota_usage"] = json!({"occupied_seats":2,"used_storage_bytes":5000});
                json!({
                    "expected": expected, "expected_ledger": ledger,
                    "licence_status":"active", "current":current,
                    "limits":{"seat_count":3,"storage_bytes":5000,"api_requests_per_minute":60}
                })
            }

            #[test]
            fn release_specific_report_checks_exact_ledger_and_native_limits() {
                let mut input = release();
                let report = evaluate(&input).unwrap();
                assert_eq!(report["database"]["state"], "verified");
                assert_eq!(report["quotas"]["seats"]["state"], "available");
                assert_eq!(report["quotas"]["storage"]["state"], "at_capacity");
                assert!(
                    report["database"]["migration_ledger"]
                        .get("sha256")
                        .is_none()
                );
                input["expected_ledger"]["sha256"] = json!("c".repeat(64));
                assert_eq!(
                    evaluate(&input).unwrap()["database"]["state"],
                    "ledger_mismatch"
                );
                input.as_object_mut().unwrap().remove("expected_ledger");
                assert!(evaluate(&input).is_none());
                input["current"]["native_inventory"]["ledger"] = json!("verified");
                assert_eq!(evaluate(&input).unwrap()["database"]["state"], "verified");
                input["current"]["migration_ledger"]["sha256"] = Value::Null;
                assert!(evaluate(&input).is_none());
            }

            #[test]
            fn missing_native_facts_and_legacy_opt_out_are_rejected() {
                for field in ["ledger", "seats", "storage"] {
                    let mut input = release();
                    input["current"]["native_inventory"]
                        .as_object_mut()
                        .unwrap()
                        .remove(field);
                    assert!(evaluate(&input).is_none());
                }
                let mut input = release();
                input["legacy_facts"] = json!(true);
                assert!(evaluate(&input).is_none());
                input["current"]
                    .as_object_mut()
                    .unwrap()
                    .remove("native_inventory");
                assert!(evaluate(&input).is_none());
                input.as_object_mut().unwrap().remove("legacy_facts");
                assert!(evaluate(&input).is_none());
                input["current"] = Value::Null;
                assert_eq!(
                    evaluate(&input).unwrap()["database"]["state"],
                    "unavailable"
                );
            }

            #[test]
            fn both_ledger_modes_reject_tampered_quota_states_and_counts() {
                for ledger in [Value::Null, json!("verified")] {
                    let mut input = release();
                    input["current"]["native_inventory"]["ledger"] = ledger;
                    for (path, bad) in [
                        ("/current/native_inventory/seats", json!("over_capacity")),
                        ("/current/native_inventory/storage", json!("available")),
                        ("/current/quota_usage/occupied_seats", json!(3)),
                        ("/current/quota_usage/used_storage_bytes", json!(4999)),
                        ("/limits/seat_count", json!(1)),
                        ("/limits/storage_bytes", json!(5001)),
                    ] {
                        let mut changed = input.clone();
                        *changed.pointer_mut(path).unwrap() = bad;
                        assert!(evaluate(&changed).is_none(), "{path}");
                    }
                }
            }
        }
    }
    mod mail {
        //! Check the observed worker mounts against the operator's native mail profile.
        //! Never inspect SMTP passwords or worker key contents.
        use serde_json::Value;
        use std::path::Path;

        const IMAGE: &str = "gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd";

        pub(super) fn matches(record: &Value, service: &str, context: &Value) -> bool {
            if !matches!(service, "mail-relay" | "notification-mail") {
                return true;
            }
            let Some(profile) = context.get("nativeMail") else {
                return true;
            };
            let Some(mounts) = record["mounts"].as_array() else {
                return false;
            };
            let relay = service == "mail-relay";
            let executable = if relay {
                "luminovia-worker"
            } else {
                "luminovia-notices"
            };
            let bound = |key: &str, file: &str, target: &str| {
                let Some(dir) = profile[key]
                    .as_str()
                    .map(Path::new)
                    .filter(|p| p.is_absolute() && p.parent().is_some())
                else {
                    return false;
                };
                let source = if file.is_empty() {
                    dir.to_owned()
                } else {
                    dir.join(file)
                };
                mounts
                    .iter()
                    .filter(|m| {
                        m["Destination"] == target
                            && m["Type"] == "bind"
                            && m["RW"] == false
                            && m["Source"].as_str() == source.to_str()
                    })
                    .count()
                    == 1
            };
            record["image"] == IMAGE
                && record["user"] == "10001:10001"
                && record["executable"] == format!("/app/{executable}")
                && mounts.len() == if relay { 3 } else { 4 }
                && bound("binaries", executable, &format!("/app/{executable}"))
                && bound("socket", "", "/run/luminovia-mail")
                && bound("credentials", "ipc.key", "/run/luminovia-mail-key/ipc.key")
                && (relay
                    || bound(
                        "credentials",
                        "smtp-password",
                        "/run/luminovia-mail-key/smtp-password",
                    ))
        }

        #[cfg(test)]
        mod tests {
            use super::*;
            use serde_json::json;
            #[test]
            fn native_profile_pins_the_implementation_and_private_mounts() {
                let context = json!({"nativeMail":{"socket":"/runtime/mail","credentials":"/runtime/keys","binaries":"/runtime/bin"}});
                for (service, executable) in [
                    ("mail-relay", "luminovia-worker"),
                    ("notification-mail", "luminovia-notices"),
                ] {
                    let bind = |source: &str, dest: &str| json!({"Type":"bind","Source":source,"Destination":dest,"RW":false});
                    let mut record = json!({"user":"10001:10001","executable":format!("/app/{executable}"),"image":IMAGE,
                "mounts":[bind("/runtime/mail","/run/luminovia-mail"),bind("/runtime/keys/ipc.key","/run/luminovia-mail-key/ipc.key"),
                bind(&format!("/runtime/bin/{executable}"),&format!("/app/{executable}"))]});
                    if service == "notification-mail" {
                        assert!(!matches(&record, service, &context));
                        record["mounts"].as_array_mut().unwrap().push(bind(
                            "/runtime/keys/smtp-password",
                            "/run/luminovia-mail-key/smtp-password",
                        ));
                    }
                    assert!(matches(&record, service, &context));
                    for (key, value) in [
                        ("image", "python"),
                        ("executable", "/app/other"),
                        ("user", "0"),
                    ] {
                        let mut changed = record.clone();
                        changed[key] = json!(value);
                        assert!(!matches(&changed, service, &context));
                    }
                    record["mounts"][0]["RW"] = json!(true);
                    assert!(!matches(&record, service, &context));
                    record["mounts"][0] = bind("/other/mail", "/run/luminovia-mail");
                    assert!(!matches(&record, service, &context));
                }
            }
        }
    }
    mod policy {
        use serde_json::{Value, json};

        /// Evaluate the final health decision from the already collected runtime facts.
        pub(super) fn evaluate(input: &Value) -> Option<Value> {
            let services = input.get("services")?.as_object()?;
            let topology = input.get("topology")?.as_str()?;
            let staged_licence = input.get("staged_licence")?.as_str()?;
            let licence_status = input.get("licence_status")?.as_str()?;
            let database = input.get("database")?;
            let quotas = input.get("quotas")?;
            let backup = input.get("backup")?;

            let native = crate::academy_registry::runtime_profile::native(input)?;
            if native
                && (services.contains_key("functions")
                    || services.contains_key("notification-mail")
                    || staged_licence != "matched")
            {
                return None;
            }
            let file_validation =
                if native || services.get("functions").and_then(Value::as_str) == Some("healthy") {
                    "format-only"
                } else {
                    "unverified"
                };
            let private_ok = super::topology::PRIVATE
                .iter()
                .filter(|name| !native || **name != "functions")
                .all(|name| services.get(*name).and_then(Value::as_str) == Some("healthy"));
            let ingress = super::topology::INGRESS;
            let ingress_ok = ingress.iter().all(|name| !services.contains_key(*name))
                || ingress
                    .iter()
                    .all(|name| services.get(*name).and_then(Value::as_str) == Some("running"));
            let healthy = matches!(staged_licence, "matched" | "legacy_metadata")
                && licence_status == "active"
                && database.get("state").and_then(Value::as_str) == Some("verified")
                && database.get("course_access").and_then(Value::as_str) == Some("active")
                && quotas.pointer("/seats/state").and_then(Value::as_str) == Some("available")
                && quotas.pointer("/storage/state").and_then(Value::as_str) == Some("available")
                && file_validation == "format-only"
                && backup.get("state").and_then(Value::as_str) == Some("fresh")
                && topology == "recognised"
                && private_ok
                && ingress_ok;
            let mut result = json!({"status": if healthy {"healthy"} else {"degraded"}, "file_validation": file_validation});
            if native {
                result["runtime_schema"] = json!(5);
            }
            Some(result)
        }
    }
    mod topology {
        use serde_json::{Map, Value, json};
        use std::collections::HashMap;
        use std::net::Ipv4Addr;

        pub(super) const PRIVATE: [&str; 8] = [
            "db",
            "auth",
            "rest",
            "realtime",
            "storage",
            "functions",
            "api-gw",
            "mail-relay",
        ];
        pub(super) const INGRESS: [&str; 2] = ["api-ingress", "web"];
        const OPTIONAL: [&str; 2] = ["mailpit", "notification-mail"];
        const MISMATCH: &str = "ownership_mismatch";

        fn ports(record: &Value, service: &str, context: &Value) -> bool {
            let Some(ports) = record["ports"].as_object() else {
                return record["ports"].is_null() && service != "web";
            };
            let mut published = 0;
            for (key, bindings) in ports {
                if bindings.is_null() {
                    continue;
                }
                let Some(list) = bindings.as_array() else {
                    return false;
                };
                if list.is_empty() {
                    continue;
                }
                let Some(port) = key.strip_suffix("/tcp") else {
                    return false;
                };
                if service != "web"
                    || !matches!(port, "80" | "443")
                    || list.len() != 1
                    || list[0]["HostIp"] != context["bindAddress"]
                    || list[0]["HostPort"] != port
                {
                    return false;
                }
                published += 1;
            }
            if service == "web" {
                published == 2
                    && context["bindAddress"]
                        .as_str()
                        .is_some_and(|s| s.parse::<Ipv4Addr>().is_ok())
            } else {
                published == 0
            }
        }

        fn mounted(record: &Value, service: &str, context: &Value) -> bool {
            if !matches!(service, "db" | "storage" | "web" | "api-ingress") {
                return true;
            }
            let Some(binding) = context["boundMounts"][service].as_array() else {
                return false;
            };
            let [destination, source, writable] = binding.as_slice() else {
                return false;
            };
            let Some(mounts) = record["mounts"].as_array() else {
                return false;
            };
            let mut matching = mounts
                .iter()
                .filter(|m| m.get("Destination") == Some(destination));
            matching.next().is_some_and(|m| {
                m["Type"] == "bind"
                    && m.get("Source") == Some(source)
                    && m.get("RW") == Some(writable)
            }) && matching.next().is_none()
        }

        fn connected(record: &Value, service: &str, network: &str, auth_id: Option<&str>) -> bool {
            let private = record["networks"]
                .as_object()
                .is_some_and(|n| n.len() == 1 && n.contains_key(network));
            match record.get("networkMode") {
                // Older inspectors did not project HostConfig.NetworkMode.
                None => private,
                Some(mode) if mode == network => private,
                Some(mode) if service == "mail-relay" => {
                    // Docker can omit network attachments when sharing Auth's namespace.
                    // Require a full container ID; a name or ID prefix can be reassigned.
                    let Some(target) = mode.as_str().and_then(|s| s.strip_prefix("container:"))
                    else {
                        return false;
                    };
                    auth_id == Some(target)
                        && (private
                            || record.get("networks").is_some_and(|n| {
                                n.is_null() || n.as_object().is_some_and(Map::is_empty)
                            }))
                }
                _ => false,
            }
        }

        fn state(
            record: &Value,
            service: &str,
            context: &Value,
            network: &str,
            auth_id: Option<&str>,
        ) -> &'static str {
            if record["project"] != context["project"]
                || !record["id"]
                    .as_str()
                    .is_some_and(luminovia_domain::upload_policy::canonical_sha256)
                || !record["image"]
                    .as_str()
                    .and_then(|s| s.rsplit_once("@sha256:"))
                    .is_some_and(|(_, hash)| {
                        luminovia_domain::upload_policy::canonical_sha256(hash)
                    })
            {
                return MISMATCH;
            }
            if record["status"] != "running" {
                return "stopped";
            }
            if !connected(record, service, network, auth_id)
                || !super::mail::matches(record, service, context)
                || !ports(record, service, context)
                || !mounted(record, service, context)
            {
                return MISMATCH;
            }
            if INGRESS.contains(&service) || service == "notification-mail" {
                "running"
            } else if record["health"] == "healthy" {
                "healthy"
            } else {
                "unhealthy"
            }
        }

        pub(super) fn evaluate(input: &Value) -> Option<Value> {
            let native = crate::academy_registry::runtime_profile::native(input)?;
            let context = input.get("context")?;
            let project = context.get("project")?.as_str()?;
            let network = format!("{project}-backend");
            let mut ingress = input.get("expectIngress")?.as_bool()?;
            let notifications = match context.get("notificationsEnabled") {
                Some(flag) if !native => Some(flag.as_bool()?),
                _ => None,
            };
            let mut index = HashMap::new();
            let mut ids = HashMap::new();
            let mut recognised = true;
            for record in input.get("records")?.as_array()? {
                let name = record["service"].as_str().unwrap_or_default();
                if native && matches!(name, "functions" | "notification-mail") {
                    return None;
                }
                recognised &= (PRIVATE.contains(&name)
                    || INGRESS.contains(&name)
                    || OPTIONAL.contains(&name))
                    && record["project"] == project;
                ingress |= INGRESS.contains(&name) && record["status"] == "running";
                if let Some(id) = record["id"].as_str()
                    && let Some(previous) = ids.insert(id, name)
                {
                    index.insert(previous, None);
                    index.insert(name, None);
                    recognised = false;
                } else if index.insert(name, Some(record)).is_some() {
                    index.insert(name, None);
                    recognised = false;
                }
            }
            // Resolve only after indexing all records, so duplicate owners and the
            // order in which Docker returned the containers cannot influence trust.
            let auth_id = index.get("auth").copied().flatten().and_then(|auth| {
                match state(auth, "auth", context, &network, None) {
                    "healthy" | "unhealthy" => auth["id"].as_str(),
                    _ => None,
                }
            });
            let mut services = Map::new();
            for name in PRIVATE
                .into_iter()
                .filter(|name| !native || *name != "functions")
                .chain(OPTIONAL.into_iter().filter(|s| {
                    index.contains_key(s)
                        || (*s == "notification-mail" && notifications == Some(true))
                }))
                .chain(INGRESS.into_iter().filter(|_| ingress))
            {
                let result = match index.get(name) {
                    None => "missing",
                    Some(None) => MISMATCH,
                    Some(Some(record)) => state(record, name, context, &network, auth_id),
                };
                if name == "notification-mail"
                    && let Some(enabled) = notifications
                {
                    recognised &= enabled == (result == "running");
                }
                recognised &= result != MISMATCH;
                services.insert(name.to_owned(), json!(result));
            }
            let mut result =
                json!({"services":services,"topology":if recognised{"recognised"}else{MISMATCH}});
            if native {
                result["runtime_schema"] = json!(5);
            }
            Some(result)
        }

        #[cfg(test)]
        mod tests {
            use super::*;

            fn record(service: &str, id: &str) -> Value {
                json!({
                    "service": service,
                    "project": "academy-test",
                    "id": id.repeat(64),
                    "image": format!("fixture@sha256:{}", "a".repeat(64)),
                    "status":"running", "health":"healthy",
                    "networkMode":"academy-test-backend", "networks":{"academy-test-backend":{}}, "ports":{}
                })
            }

            fn fixture() -> Value {
                let mut relay = record("mail-relay", "b");
                relay["networkMode"] = json!(format!("container:{}", "a".repeat(64)));
                relay["networks"] = json!({});
                json!({"expectIngress":false,"context":{"project":"academy-test"},
               "records":[relay,record("auth","a")]})
            }

            #[test]
            fn relay_shares_only_the_exact_running_auth_namespace() {
                let good = fixture();
                let state =
                    |input: &Value| evaluate(input).unwrap()["services"]["mail-relay"].clone();
                assert_eq!(state(&good), "healthy");
                for (index, key, value) in [
                    (0, "networkMode", json!("container:aaaa")),
                    (
                        0,
                        "networkMode",
                        json!(format!("container:{}", "c".repeat(64))),
                    ),
                    (0, "networkMode", json!("host")),
                    (0, "networks", json!({"foreign":{}})),
                    (
                        1,
                        "networks",
                        json!({"academy-test-backend":{}, "public":{}}),
                    ),
                    (1, "networkMode", json!("host")),
                    (1, "project", json!("other")),
                    (1, "status", json!("exited")),
                    (1, "ports", json!({"25/tcp":[{"HostPort":"25"}]})),
                    (0, "ports", json!({"25/tcp":[{"HostPort":"25"}]})),
                ] {
                    let mut bad = good.clone();
                    bad["records"][index][key] = value;
                    assert_eq!(state(&bad), MISMATCH, "{index} {key}");
                }
                let mut absent = good.clone();
                absent["records"].as_array_mut().unwrap().pop();
                assert_eq!(state(&absent), MISMATCH);
                for duplicate in [record("auth", "c"), record("rest", "a")] {
                    let mut bad = good.clone();
                    bad["records"].as_array_mut().unwrap().push(duplicate);
                    assert_eq!(state(&bad), MISMATCH);
                    assert_eq!(evaluate(&bad).unwrap()["topology"], MISMATCH);
                }
            }

            #[test]
            fn private_and_legacy_direct_networks_still_require_the_project_network() {
                let mut input = fixture();
                input["records"][0] = record("mail-relay", "b");
                assert_eq!(evaluate(&input).unwrap()["topology"], "recognised");
                for record in input["records"].as_array_mut().unwrap() {
                    record.as_object_mut().unwrap().remove("networkMode");
                }
                assert_eq!(evaluate(&input).unwrap()["topology"], "recognised");
                input["records"][0]["networks"] = json!({});
                assert_eq!(evaluate(&input).unwrap()["topology"], MISMATCH);
            }

            #[test]
            fn notification_worker_must_follow_the_explicit_runtime_setting() {
                let mut input = fixture();
                let recognised =
                    |input: &Value| evaluate(input).unwrap()["topology"] == "recognised";
                assert!(recognised(&input));
                input["context"]["notificationsEnabled"] = json!(true);
                assert!(!recognised(&input));
                assert_eq!(
                    evaluate(&input).unwrap()["services"]["notification-mail"],
                    "missing"
                );
                input["records"]
                    .as_array_mut()
                    .unwrap()
                    .push(record("notification-mail", "c"));
                assert!(recognised(&input));
                input["context"]["notificationsEnabled"] = json!(false);
                assert!(!recognised(&input));
                input["records"][2]["status"] = json!("exited");
                assert!(recognised(&input));
                input["context"]["notificationsEnabled"] = json!(true);
                assert!(!recognised(&input));
                input["context"]
                    .as_object_mut()
                    .unwrap()
                    .remove("notificationsEnabled");
                assert!(recognised(&input));
            }
        }
    }
    use serde_json::Value;
    use std::io::{self, Read};

    pub(super) fn run(topology_only: bool) -> Option<Value> {
        const LIMIT: u64 = 2 * 1024 * 1024;
        let mut bytes = Vec::new();
        io::stdin()
            .lock()
            .take(LIMIT + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() as u64 > LIMIT {
            return None;
        }
        let mut input: Value = serde_json::from_slice(&bytes).ok()?;
        if topology_only {
            return topology::evaluate(&input);
        }
        // A missing legacy field differs from a present but malformed digest.
        // Older monitors supply the already classified staged_licence.
        if let Some(raw) = input.get("licence_digest") {
            let expected = raw.as_str()?;
            if !luminovia_domain::upload_policy::canonical_sha256(expected)
                || input.get("staged_licence").is_some()
            {
                return None;
            }
            let status = match input.get("staged_digest") {
                None => "legacy_metadata",
                Some(digest) if digest == expected => "matched",
                _ => "target_mismatch",
            };
            input["staged_licence"] = Value::from(status);
        }
        let mut result = inventory::evaluate(&input)?;
        input["database"] = result["database"].take();
        input["quotas"] = result["quotas"].take();
        let mut report = policy::evaluate(&input)?;
        report["staged_licence"] = input["staged_licence"].take();
        report["database"] = input["database"].take();
        report["quotas"] = input["quotas"].take();
        Some(report)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
        use ed25519_dalek::{Signer, SigningKey, pkcs8::EncodePublicKey};
        use serde_json::json;
        use std::time::{SystemTime, UNIX_EPOCH};

        fn native_fixture() -> Value {
            let expected = json!({"installation_id":"9b225490-5319-4b8c-b551-e5ce93a2fafe","edition":"customer-managed","release_commit":"a".repeat(40)});
            let mut profile = expected.clone();
            profile["observed_at"] = json!(
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_secs()
            );
            profile["licence_sha256"] = json!("b".repeat(64));
            profile["owners"] = json!({"schemaVersion":5,"deliveryOwner":"native-delivery-v1","functionOwner":"native-functions-v1","relayOwner":"native-relay-v1","composeOwner":"native-compose-v1"});
            profile["profile"] = json!({"nativeFunctionsRecorded":true,"nativeRelayRecorded":true,"nativeComposeRecorded":true,
                "inventory":{"edgeInputs":0,"legacyDeliveryWorkers":0,"pythonRelay":false}});
            profile["probes"] = json!({"rust_api":"healthy","file_validation":"format-only"});
            let wire =
                crate::academy_registry::runtime_profile::prepare(&json!({"profile":profile}))
                    .unwrap()["wire"]
                    .as_str()
                    .unwrap()
                    .to_owned();
            let key = SigningKey::from_bytes(&[8; 32]);
            let public =
                URL_SAFE_NO_PAD.encode(key.verifying_key().to_public_key_der().unwrap().as_bytes());
            let signature = URL_SAFE_NO_PAD.encode(
                key.sign(format!("Luminovia Academy Native Runtime v1\n{wire}").as_bytes())
                    .to_bytes(),
            );
            json!({"expected":expected,"licence_digest":profile["licence_sha256"],"native_profile":{"public_key":public,"envelope":{"signature":signature,"wire":wire}},
            "expectIngress":false,"context":{"project":"academy-9b22549053194b8cb551e5ce93a2fafe"},"records":[],
            "topology":"recognised","staged_licence":"matched","licence_status":"active","database":{"state":"verified","course_access":"active"},
            "quotas":{"seats":{"state":"available"},"storage":{"state":"available"}},"backup":{"state":"fresh"},
            "services":{"db":"healthy","auth":"healthy","rest":"healthy","realtime":"healthy","storage":"healthy","api-gw":"healthy","mail-relay":"healthy"}})
        }
        #[test]
        fn native_health_still_requires_all_core_services() {
            let mut input = native_fixture();
            let topology = topology::evaluate(&input).unwrap();
            assert_eq!(topology["runtime_schema"], 5);
            assert!(topology["services"].get("functions").is_none());
            assert_eq!(topology["services"]["db"], "missing");
            assert_eq!(policy::evaluate(&input).unwrap()["status"], "healthy");
            for name in ["functions", "notification-mail"] {
                let mut bad = input.clone();
                bad["records"] = json!([{"service":name}]);
                bad["services"][name] = json!("healthy");
                assert!(topology::evaluate(&bad).is_none());
                assert!(policy::evaluate(&bad).is_none());
            }
            input["services"]["storage"] = json!("missing");
            assert_eq!(policy::evaluate(&input).unwrap()["status"], "degraded");
            input["services"]["storage"] = json!("healthy");
            input.as_object_mut().unwrap().remove("native_profile");
            assert_eq!(
                topology::evaluate(&input).unwrap()["services"]["functions"],
                "missing"
            );
            assert_eq!(policy::evaluate(&input).unwrap()["status"], "degraded");
            input["services"]["functions"] = json!("healthy");
            assert_eq!(policy::evaluate(&input).unwrap()["status"], "healthy");
        }
    }
}
use crate::{academy_operator, academy_public, academy_registry};

pub(crate) async fn run(args: &[std::ffi::OsString]) -> std::process::ExitCode {
    #[cfg(target_os = "linux")]
    if let [mode, stage] = args
        && mode == "--publish-browser"
    {
        if academy_exchange::publish(std::path::Path::new(stage)).is_err() {
            eprintln!("academy_install_atomic_replacement_failed");
            return std::process::ExitCode::FAILURE;
        }
        return std::process::ExitCode::SUCCESS;
    }
    #[cfg(target_os = "linux")]
    if args.first().is_some_and(|s| s == "--offboard") {
        match academy_export::host::run(&args[1..]) {
            Ok(receipt) => {
                println!("{receipt}");
                return std::process::ExitCode::SUCCESS;
            }
            Err(_) => {
                eprintln!("academy_offboard_rejected");
                return std::process::ExitCode::FAILURE;
            }
        }
    }
    if args.first().is_some_and(|s| s == "--recovery") {
        match academy_operator::recovery::run(&args[1..]) {
            Ok(receipt) => {
                println!("{receipt}");
                return std::process::ExitCode::SUCCESS;
            }
            Err(reason) => {
                eprintln!("{reason}");
                return std::process::ExitCode::FAILURE;
            }
        }
    }
    if let [mode] = args {
        if mode == "--browser-inventory" {
            if let Err(reason) = academy_registry::sbom_build::run() {
                eprintln!("academy_inventory_rejected: {reason}");
                return std::process::ExitCode::FAILURE;
            }
            return std::process::ExitCode::SUCCESS;
        }
        if mode == "--browser-clients" {
            if let Err(reason) = academy_registry::clients::run() {
                eprintln!("academy_clients_rejected: {reason}");
                return std::process::ExitCode::FAILURE;
            }
            return std::process::ExitCode::SUCCESS;
        }
        if mode == "--browser-pack" || mode == "--browser-index" || mode == "--browser-sbom" {
            if let Err(reason) = academy_registry::archive::run(mode.to_str().unwrap_or_default()) {
                eprintln!("academy_archive_rejected: {reason}");
                return std::process::ExitCode::FAILURE;
            }
            return std::process::ExitCode::SUCCESS;
        }
        if mode == "--public-evidence" {
            match academy_public::offline() {
                Ok(value) => {
                    println!("{value}");
                    return std::process::ExitCode::SUCCESS;
                }
                Err(reason) => {
                    eprintln!("academy_public_{reason}");
                    return std::process::ExitCode::FAILURE;
                }
            }
        }
        if mode == "--check-public" {
            match academy_public::run().await {
                Ok(count) => {
                    println!("{count}");
                    return std::process::ExitCode::SUCCESS;
                }
                Err(reason) => {
                    eprintln!("academy_public_{reason}");
                    return std::process::ExitCode::FAILURE;
                }
            }
        }
        if mode == "--registry-plan" {
            let Some(result) = academy_registry::run() else {
                eprintln!("academy_registry_rejected");
                return std::process::ExitCode::FAILURE;
            };
            println!("{result}");
            return std::process::ExitCode::SUCCESS;
        }
        if mode == "--health-topology" || mode == "--health-report" {
            let Some(report) = academy_health::run(mode == "--health-topology") else {
                eprintln!("academy_health_rejected");
                return std::process::ExitCode::FAILURE;
            };
            println!("{report}");
            return std::process::ExitCode::SUCCESS;
        }
        if mode == "--validate-terms" {
            let Ok(window) = academy_operator::inspect_terms() else {
                eprintln!("academy_licence_terms");
                return std::process::ExitCode::FAILURE;
            };
            println!("{window}");
            return std::process::ExitCode::SUCCESS;
        }
        if mode == "--verify-licence" || mode == "--verify-renewal" {
            match academy_operator::offline(mode == "--verify-renewal") {
                Ok(receipt) => {
                    println!("{receipt}");
                    return std::process::ExitCode::SUCCESS;
                }
                Err(error) => {
                    let code = match error.to_string().as_str() {
                        "academy_install_renewal_inactive" => "academy_install_renewal_inactive",
                        "academy_install_renewal_issue_time" => {
                            "academy_install_renewal_issue_time"
                        }
                        _ => "academy_licence_rejected",
                    };
                    eprintln!("{code}");
                    return std::process::ExitCode::FAILURE;
                }
            }
        }
        if academy_export::dispatch(mode).is_err() {
            eprintln!("academy_export_rejected");
            return std::process::ExitCode::FAILURE;
        }
        return std::process::ExitCode::SUCCESS;
    }
    match academy_operator::run().await {
        Ok(receipt) => {
            println!("{receipt}");
            std::process::ExitCode::SUCCESS
        }
        Err(error) if error.is::<academy_operator::StatusTargetMismatch>() => {
            eprintln!("academy_status_target_mismatch");
            std::process::ExitCode::from(42)
        }
        Err(_) => {
            eprintln!("academy_installation_database_rejected");
            std::process::ExitCode::FAILURE
        }
    }
}
