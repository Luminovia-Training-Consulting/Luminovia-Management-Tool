//! Only the compatibility verifier may admit a previously reviewed catalogue.
//! The operator supplies today's contract independently of the archive.
use super::{
    catalogue_digest::digest,
    catalogue_history::{CATALOGUES, WORKFLOWS},
    signature,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const API: &str = "Customer API differs from the reviewed course profile.";
const WORKFLOW: &str = "Customer workflow index differs from the reviewed contract.";
const CAP: &str = "/paths/~1rest~1v1~1rpc~1installation_capabilities/get/responses/200/content/application~1json/schema/properties";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Contract {
    client_format: String,
    api: Value,
    workflows: Value,
    release: Option<Value>,
}
impl Contract {
    pub(super) fn version(&self) -> Option<&str> {
        if self.client_format != "academy-clients-v1" {
            return None;
        }
        self.api
            .pointer("/info/version")?
            .as_str()
            .filter(|v| !v.is_empty())
    }

    // Recheck the detached proof against the exact manifest and ZIP here.
    // The host checked the licence and independently selected the trust key.
    fn authenticated(&self, bytes: &[u8], brand: &Value) -> Option<()> {
        let proof = self.release.as_ref()?;
        signature::release(proof)?;
        let wire = proof["manifest"].as_str()?;
        if luminovia_backend::hex::encode_lower(&Sha256::digest(wire.as_bytes()))
            != proof["manifest_sha256"].as_str()?
        {
            return None;
        }
        let m: Value = serde_json::from_str(wire.strip_prefix('\u{feff}').unwrap_or(wire)).ok()?;
        if ["installationId", "edition", "sourceRevision", "name"]
            .iter()
            .any(|key| m[*key] != brand[*key])
            || m["archive"]["sha256"]
                != luminovia_backend::hex::encode_lower(&Sha256::digest(bytes))
        {
            return None;
        }
        Some(())
    }

    pub(super) fn validate(
        &self,
        mut api: Value,
        workflow: Option<&[u8]>,
        brand: &Value,
        archive: Option<&[u8]>,
    ) -> Result<(), &'static str> {
        let current = self.version().ok_or(API)?;
        let version = api
            .pointer("/info/version")
            .and_then(Value::as_str)
            .ok_or(API)?
            .to_owned();
        let title = format!("{} API", brand["name"].as_str().ok_or(API)?);
        let identity = &self.api["x-portal-installation"];
        if identity != &api["x-portal-installation"] {
            return Err(API);
        }
        let mut pinned = None;
        if archive.is_some() && version == "1.1.0" {
            if api
                != json!({
                    "openapi":"3.1.0","servers":self.api["servers"],"x-portal-installation":identity,
                    "info":{"title":title,"version":"1.1.0","description":"Customer operations become available only when the installation has passed the edition readiness checks."},
                    "paths":{},"components":{"securitySchemes":{}}
                })
            {
                return Err("Historic customer API differs from the original catalogue.");
            }
        } else if api != self.api {
            self.authenticated(archive.ok_or(API)?, brand).ok_or(API)?;
            let properties = api.pointer(CAP).ok_or(API)?;
            if api["info"]["title"] != title
                || api["servers"] != self.api["servers"]
                || properties["installation_id"] != json!({"const":brand["installationId"]})
                || properties["edition"] != json!({"const":brand["edition"]})
            {
                return Err(API);
            }
            // Remove only the fields whose exact values were checked above.
            api["info"]["title"] = Value::Null;
            *api.pointer_mut("/servers/0/url").ok_or(API)? = Value::Null;
            api["x-portal-installation"]["installation_id"] = Value::Null;
            api["x-portal-installation"]["edition"] = Value::Null;
            let fields = api.pointer_mut(CAP).ok_or(API)?;
            fields["installation_id"]["const"] = Value::Null;
            fields["edition"]["const"] = Value::Null;
            let hash = digest(&api).ok_or(API)?;
            if !CATALOGUES.contains(&hash.as_str()) {
                return Err(API);
            }
            pinned = WORKFLOWS
                .iter()
                .find_map(|(id, workflow)| (*id == hash).then_some(*workflow));
        }
        if version == current || pinned.is_some() || workflow.is_some() {
            let mut actual: Value =
                serde_json::from_slice(workflow.ok_or(WORKFLOW)?).map_err(|_| WORKFLOW)?;
            if let Some(expected) = pinned {
                if actual["apiVersion"] != version || &actual["installation"] != identity {
                    return Err(WORKFLOW);
                }
                actual["installation"]["installation_id"] = Value::Null;
                actual["installation"]["edition"] = Value::Null;
                if digest(&actual).as_deref() != Some(expected) {
                    return Err(WORKFLOW);
                }
            } else if actual != self.workflows {
                return Err(WORKFLOW);
            }
        }
        Ok(())
    }
}
