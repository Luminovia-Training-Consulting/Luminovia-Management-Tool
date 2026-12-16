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
