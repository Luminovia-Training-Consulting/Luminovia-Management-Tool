//! Offline private registry decisions. The caller retains its registry lock
//! and signing keys. No paths, subprocesses or database access here.
pub(crate) mod archive;
mod archive_writer {
    use std::io::{Cursor, Write};
    use zip::{CompressionMethod, DateTime, ZipWriter, write::SimpleFileOptions};

    pub(super) fn write(files: &[(&str, &[u8])]) -> Option<Vec<u8>> {
        let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default()
            .system(zip::System::Unix)
            .compression_method(CompressionMethod::Stored)
            .last_modified_time(DateTime::from_date_and_time(2000, 1, 1, 0, 0, 0).ok()?)
            .unix_permissions(0o100644);
        for (path, bytes) in files {
            archive
                .start_file(format!("browser/{path}"), options)
                .ok()?;
            archive.write_all(bytes).ok()?;
        }
        Some(archive.finish().ok()?.into_inner())
    }
}
mod browser_inventory;
mod browser_sbom {
    use serde_json::Value;
    use sha2::{Digest, Sha256};
    use std::collections::{BTreeMap, HashSet};

    pub(super) fn validate(
        files: &BTreeMap<&str, &[u8]>,
        revision: &str,
        edition: &str,
    ) -> Result<(), &'static str> {
        let sbom = files.get("api/browser-sbom.cdx.json");
        let notices = files.get("api/dependency-licenses.txt");
        if sbom.is_none() && notices.is_none() {
            return Ok(());
        }
        let (Some(sbom), Some(notices)) = (sbom, notices) else {
            return Err("Incomplete Academy browser dependency inventory.");
        };
        let doc: Value = serde_json::from_slice(sbom).map_err(
            |_| "Academy browser dependency inventory differs from the signed delivery.",
        )?;
        let props = doc
            .pointer("/metadata/properties")
            .and_then(Value::as_array);
        let digest = luminovia_domain::hex::encode_lower(&Sha256::digest(notices));
        if doc["bomFormat"] != "CycloneDX"
            || doc["specVersion"] != "1.6"
            || doc["version"] != 1
            || doc
                .pointer("/metadata/component/version")
                .and_then(Value::as_str)
                != Some(revision)
            || props.is_none_or(|p| {
                p.iter().filter(|x| x["name"] == "academy:edition").count() != 1
                    || !p
                        .iter()
                        .any(|x| x["name"] == "academy:edition" && x["value"] == edition)
                    || p.iter()
                        .filter(|x| x["name"] == "academy:dependency-notices-sha256")
                        .count()
                        != 1
                    || !p.iter().any(|x| {
                        x["name"] == "academy:dependency-notices-sha256" && x["value"] == digest
                    })
            })
            || doc
                .pointer("/components")
                .and_then(Value::as_array)
                .is_none_or(|c| c.is_empty())
        {
            return Err("Academy browser dependency inventory differs from the signed delivery.");
        }
        let components = doc["components"]
            .as_array()
            .ok_or("Academy browser dependency inventory differs from the signed delivery.")?;
        let mut refs = HashSet::new();
        let mut has_worker = false;
        for c in components {
            let invalid = "Academy browser dependency does not resolve to a delivered file.";
            let ref_id = c["bom-ref"].as_str().ok_or(invalid)?;
            let component_files = c["properties"].as_array().ok_or(invalid)?;
            if ref_id.is_empty()
                || !refs.insert(ref_id)
                || !matches!(c["type"].as_str(), Some("file" | "library"))
                || c["name"].as_str().is_none_or(str::is_empty)
                || c["version"].as_str().is_none_or(str::is_empty)
                || c["licenses"].as_array().is_none_or(|x| x.is_empty())
                || component_files.is_empty()
                || component_files.iter().any(|p| {
                    p["name"] != "academy:shipped-in"
                        || p["value"].as_str().is_none_or(|path| {
                            path == "api/browser-sbom.cdx.json"
                                || path == "api/dependency-licenses.txt"
                                || !files.contains_key(path)
                        })
                })
            {
                return Err(invalid);
            }
            has_worker |= component_files.iter().any(|p| {
                p["value"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("workbox-"))
            });
        }
        let needs_workbox = files
            .get("sw.js")
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
            .is_some_and(|sw| sw.contains("workbox-"));
        if needs_workbox && !has_worker {
            return Err("Academy browser inventory omits the delivered worker dependencies.");
        }
        Ok(())
    }
}
mod browser_secrets;
mod browser_shell {
    use serde_json::{Value, json};
    use std::collections::BTreeMap;

    pub(super) fn validate(
        files: &BTreeMap<&str, &[u8]>,
        brand: &Value,
        current_version: &str,
    ) -> Result<Value, &'static str> {
        let index = std::str::from_utf8(
            files
                .get("index.html")
                .ok_or("Required customer browser files are missing.")?,
        )
        .map_err(|_| "Required customer browser files are missing.")?;
        let api_bytes = files
            .get("api/openapi.json")
            .ok_or("Required customer browser files are missing.")?;
        let pwa_bytes = files
            .get("manifest.webmanifest")
            .ok_or("Required customer browser files are missing.")?;
        let worker_bytes = files
            .get("sw.js")
            .ok_or("Required customer browser files are missing.")?;
        let api: Value = serde_json::from_slice(api_bytes)
            .map_err(|_| "Customer API differs from the reviewed course profile.")?;
        let pwa: Value = serde_json::from_slice(pwa_bytes)
            .map_err(|_| "The PWA manifest does not match the specified academy.")?;
        let worker = std::str::from_utf8(worker_bytes)
            .map_err(|_| "The PWA cache does not pass edition preflight.")?;
        let name = brand["name"]
            .as_str()
            .ok_or("Browser title, locale, theme or icons do not match the specified academy.")?;
        let lang = brand["defaultLanguage"]
            .as_str()
            .ok_or("Browser title, locale, theme or icons do not match the specified academy.")?;
        let color = brand["themeColor"]
            .as_str()
            .ok_or("Browser title, locale, theme or icons do not match the specified academy.")?;
        let escape = name.replace('&', "&amp;").replace('"', "&quot;");
        let mut js = false;
        for (pos, _) in index.match_indices("\"/assets/") {
            let before = &index[..pos];
            if !before.ends_with("src=") && !before.ends_with("href=") {
                continue;
            }
            let Some((path, _)) = index[pos + 2..].split_once('"') else {
                continue;
            };
            if !files.contains_key(path) {
                return Err("The browser entry point references missing runtime assets.");
            }
            js |= path.ends_with(".js");
        }
        if !js {
            return Err("The browser entry point references missing runtime assets.");
        }
        if !index.contains(&format!("<title>{escape}</title>"))
            || !index.contains(&format!("lang=\"{lang}\""))
            || !index.contains(&format!("content=\"{color}\""))
            || !index.contains("href=\"/icons/icon-192.png\"")
            || !index.contains("href=\"/icons/apple-touch-icon.png\"")
        {
            return Err(
                "Browser title, locale, theme or icons do not match the specified academy.",
            );
        }
        let expected_icons = json!([
          {"src":"/icons/icon-192.png","sizes":"192x192","type":"image/png"},
          {"src":"/icons/icon-512.png","sizes":"512x512","type":"image/png"},
          {"src":"/icons/maskable-512.png","sizes":"512x512","type":"image/png","purpose":"maskable"}
        ]);
        if pwa["name"] != brand["name"]
            || pwa["short_name"] != brand["shortName"]
            || pwa["lang"] != brand["defaultLanguage"]
            || pwa["theme_color"] != brand["themeColor"]
            || pwa["start_url"] != "/"
            || pwa["scope"] != "/"
            || pwa["icons"] != expected_icons
        {
            return Err("The PWA manifest does not match the specified academy.");
        }
        if api["x-portal-installation"]
            != json!({"installation_id":brand["installationId"],"edition":brand["edition"],"customer_ready":false})
        {
            return Err("The API installation identity is missing or mismatched.");
        }
        if api.pointer("/info/version").and_then(Value::as_str) == Some(current_version)
            && worker.split(['"', '\'']).any(|s| {
                matches!(
                    s.strip_prefix('/').unwrap_or(s),
                    "manifest.webmanifest" | "icons/apple-touch-icon.png"
                )
            })
        {
            return Err("The PWA cache cannot contain runtime-managed branding assets.");
        }
        if !worker.contains("push-sw.js")
            || worker.contains("luminovia-logo")
            || (worker.contains("workbox-")
                && (!worker.contains("brand/academy-logo.png")
                    || !worker.contains("icons/icon-512.png")))
        {
            return Err("The PWA cache does not pass edition preflight.");
        }
        Ok(api)
    }
}
mod catalogue {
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
            if luminovia_domain::hex::encode_lower(&Sha256::digest(wire.as_bytes()))
                != proof["manifest_sha256"].as_str()?
            {
                return None;
            }
            let m: Value =
                serde_json::from_str(wire.strip_prefix('\u{feff}').unwrap_or(wire)).ok()?;
            if ["installationId", "edition", "sourceRevision", "name"]
                .iter()
                .any(|key| m[*key] != brand[*key])
                || m["archive"]["sha256"]
                    != luminovia_domain::hex::encode_lower(&Sha256::digest(bytes))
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
}
mod catalogue_digest {
    //! Keep the reviewed JavaScript fingerprints stable. Integer-index keys
    //! precede UTF-16-sorted properties. Arrays retain their original order.
    //! Feed SHA-256 directly to avoid another copy of the complete document.
    use serde_json::Value;
    use sha2::{Digest, Sha256};

    fn index_key(key: &str) -> Option<u32> {
        if key == "0" {
            return Some(0);
        }
        if key.is_empty() || key.starts_with('0') || !key.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let value = key.parse::<u64>().ok()?;
        (value < u32::MAX as u64).then_some(value as u32)
    }

    fn key_order(a: &str, b: &str) -> std::cmp::Ordering {
        match (index_key(a), index_key(b)) {
            (Some(a), Some(b)) => a.cmp(&b),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => a.encode_utf16().cmp(b.encode_utf16()),
        }
    }

    struct HashWriter<'a>(&'a mut Sha256);

    impl std::io::Write for HashWriter<'_> {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.update(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn write_value(value: &Value, out: &mut Sha256) -> Result<(), ()> {
        match value {
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
                serde_json::to_writer(HashWriter(out), value).map_err(|_| ())
            }
            Value::Array(values) => {
                out.update(b"[");
                for (index, item) in values.iter().enumerate() {
                    if index > 0 {
                        out.update(b",");
                    }
                    write_value(item, out)?;
                }
                out.update(b"]");
                Ok(())
            }
            Value::Object(object) => {
                let mut keys: Vec<_> = object.keys().collect();
                keys.sort_by(|a, b| key_order(a, b));
                out.update(b"{");
                for (index, key) in keys.into_iter().enumerate() {
                    if index > 0 {
                        out.update(b",");
                    }
                    serde_json::to_writer(HashWriter(&mut *out), key).map_err(|_| ())?;
                    out.update(b":");
                    write_value(&object[key], out)?;
                }
                out.update(b"}");
                Ok(())
            }
        }
    }

    pub(super) fn digest(document: &Value) -> Option<String> {
        let mut canonical = Sha256::new();
        write_value(document, &mut canonical).ok()?;
        Some(luminovia_domain::hex::encode_lower(&canonical.finalize()))
    }
}
mod catalogue_history {
    pub(super) const CATALOGUES: &[&str] = &[
        "193ee8fbcd27ef61541dbc590ad4ae49c7e1170413843779ba72aadeb314cc19", // 1.2.0 at 9fc7124b
        "53dc4e16854b8da09dfa47ca7b3b0882bf844916eeb5a82fd54a919e73019f2a", // 1.3.0 at a14b2bf1
        "9cc7a71d028c715080c16f3fc9828ec5eb20a29ec19ecf3a9ac77508f39dbb95", // 1.4.0 at 731f644a
        "ba24dc961d0fa4420504a30cc7ca95ef4f61194224af8388fc555038a4ca35a9", // 1.5.0 at 3e3b813e
        "e19599cb547f487c1f35d853070fe8781ec4b06f545b6ba6dcaa0859def6d8a6", // 1.6.0 at 0463b0e9
        "5f307b8f9fc211356c01cca2914027239dd13d0871c5ab65fc7c1fc2cd82a28e", // 1.7.0 at c9f7b5cb
        "44d2a909c86d8c6f916bb37233524550f62b9acc5f374795edf280663fa53f1b", // 1.8.0 at 77967930
        "341d6a96873640dd27a134ef41e588d58a04ea0b7904a0da4e7ccee44b30e726", // 1.9.0 at 804eef6f
        "f75ff4c7c483ad495a9f922b79b9b5af30373e2ec3d4b3d075bd42dba7b5d421", // 1.10.0 at 110c0fc7
        "77a6e204bad3611ee62dadd3adcb4117a188d26ca66b28488a6ec743f92a57b1", // 1.10.0 at e4de7f5c
        "1da01bcd83818c8a2b5ef3870dfd834ae83cc835a8ae49f7852365aeaddd2eca", // 1.10.0 at 6559dda0
        "1be1659610492cdf09549ada6b1bc911c3078835ca57eb0b99d56c21f8b83b34", // 1.11.0 at 47a1a01a
        "c211b4b4d39554279e5c6aa244664425712721f1514f3157c3c6c1b50a183db8", // 1.11.0 at 0598f02f
        "4dfabdf95e002ecc600a89d7e5fb514ddeabac25c93d9674d22a7b2cc26ce802", // 1.12.0 at f3566df4
        "06f3245a20e1e37b10bfc24555e305b76634058b02a9dcbf67bcf55a0f760706", // 1.13.0 at 29cb416b
        "38baff0f6c0645806c171f34ce6315ecb80c90648f25cc545e5eabb7b01595c1", // 1.13.0 at eb70d4c1
        "347d199d9d7ae5910b073edb59d81cf3a13102e8c16b935628d95a85ed59ab15", // 1.14.0 at 0c5dc0b7
        "c0fbb7602238e0415aabf411d87c36243d20a4c05cedf9a081bce7ff16bf4068", // 1.15.0 at 8c0ffb25
        "e93e0540d0b71fa919ab4229601ad83966c635fb4a4a42713870b201b4af4559", // 1.16.0 at f52a291d
        "0a55af348cc077552579ea62e8601ac9314264c3a218ce4dabeb3037a9f12d45", // 1.16.0 at 81dabb85
        "f36a3b5c5baa0793ac6974f9ecac555ebbb284cd327e7684398f34f78676991c", // 1.17.0 at 35fd7b04
        "1ccca68d725f9e1963262f0d681c3e10e3408de9dcf57d247e460987940f3d55", // 1.17.0 at 1b039ae5
        "3af7271f0bcc77ce87e56fdbaee4f706486f108097d77a7978de73c1e9c78b32", // 1.18.0 at 325f1736
        "7a684096aec80074d984d307cc6629d11e8a84feda7385878b032003b38c024c", // 1.18.0 at b86c6927
        "36db1a6eee90c837ab19872cc24297543be6bba398d5669c3a0c97f233120792", // 1.19.0 at bda967fa
        "3c04917afcd2375d0505d771412f425d32a95232ad957601d927b0d34f468001", // 1.20.0 at e4763f06
        "b7d534eb7db74ff7bc2e4a48826d374d005e7d85fdf8a32f1c35c062b1b386ba", // 1.21.0 at ff12036f
        "42af2ce29e10952417230a4af184aad7811c60c0e63baea797549eeba015f263", // 1.22.0 at 2bea4aa6
        "f11b8701a3a21471a5aa512056eeec20dadd26252a3d5a199295686f047438a2", // 1.23.0 at d355a867
        "48cd02400c2caa6d17adef84661d171fa43fd5ec6e5a8b76365f92d06e95cb0e", // 1.24.0 at 746e1b2c
        "525694fd71b2da5fdb0e9db2d191709561e49fbcf757f08a8f5c5e00d93205e6", // 1.25.0 at 07dc3047
        "ca0d23471b82a757384bba6c4cbd69aa0ea6a2ac18ce9eeac732660e6f890684", // 1.26.0 at 2f8409fc
        "35c70d4d2eb31dcf558b00f59b4fc78dd4084900996cc5a7f15d15277df46a2c", // 1.27.0 at 80f1cf71
        "18da7946feae760905ee6e84074c1f10a1f9eab652739c928cd8584045e63dc5", // 1.28.0 at 6dbe42ab
        "aaddce805db2ca452464911eb2584732c9775fe1293e2ef6afa9cd6601f54765", // 1.29.0 at ef8a724f
        "357c7a0b831c57e752e1c900bc88e4907108957054e3a4a74aec53d2fa5dc26a", // 1.30.0 at 72b60eec
        "abdf4557bc499a06e85cf92bf9f900cf9ef135f21e32a72eba037906c368c0a7", // 1.31.0 at dac6ad2c
        "7258117b1fb505f2e1a612fdc20282cc4a80c80c24f7d2e0917aeac08993b10f", // 1.32.0 at 80b21cca
        "a26045e621e5519cbfe4580bfdcf00e68fc2712c795671a74c90e283fb9b5296", // 1.33.0 at bb83068f
        "d4c139a21fa64fb6a39d8a0596b828afb2162e59f6033ccbcbfed6150d0a5b5d", // 1.34.0 at dc5d10bb
        "2aa99ba92870cbe472fd9a44ec688ce2017321140bc25f5d3275b2a9bf344530", // 1.35.0 at a47ed0da
        "ed65d5c0c0e5d3e100f44dea53978c37c06c97d391eb7dbb8f5123348a2df6a9", // 1.36.0 at a7acbdfb
        "2cdb94859a7ad8264987406b1b3add7fa2563c007c01f1f017d81667c22ff93d", // 1.36.0 at ca0ef6e9
        "2647f0e2741685481803398ce567e89efc4e83429961c0cfc9a3adb2eee62623", // 1.36.0 at af97d678
        "1d4cb0a7caf5c84dbf4459822f42c45df7bdd24de2a15c5dcc79b528d34d9702", // 1.36.0 at ab9248c0
        "b67f2a025e0df68b1933c4e5cc98225326a58b743aefbe870e46da6c11cec035", // 1.37.0 at dc159a63
        "7f59813264e4c5dbad1ab5a71506828674d84901d12bda640068dc1458e5398f", // 1.37.0 at ad17eff0
        "76a6e18c85ff66cf4e235a740e899486b376a9a87c1a24bae8873203807cc96a", // 1.37.0 at 9b828637
        "7a4d993d7e5892114913041d8f22414a2ad26a4854f6ff2295966a2022d13c1c", // 1.38.0 at 1a5d90d5
    ];
    pub(super) const WORKFLOWS: &[(&str, &str)] = &[(
        "7a4d993d7e5892114913041d8f22414a2ad26a4854f6ff2295966a2022d13c1c",
        "16b7001de9c8063ae58fd278b139e82f12492eb7adad774fdcafd93201757f0b",
    )];
}
mod client_path {
    /// Extract unique OpenAPI path placeholders from an approved Academy client path.
    pub(super) fn parameters(path: &str) -> Option<Vec<String>> {
        let mut parts = path.split('/');
        if !parts.next()?.is_empty() {
            return None;
        }
        let family = parts.next()?;
        if !matches!(family, "rest" | "functions") || parts.next()? != "v1" {
            return None;
        }
        let mut result = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut saw_segment = false;
        for segment in parts {
            if segment.is_empty() {
                return None;
            }
            saw_segment = true;
            if let Some(name) = segment.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
                let mut chars = name.chars();
                let first = chars.next()?;
                if !(first.is_ascii_alphabetic() || first == '_')
                    || !chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
                    || !seen.insert(name)
                {
                    return None;
                }
                result.push(name.to_owned());
            } else if !segment
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            {
                return None;
            }
        }
        saw_segment.then_some(result)
    }
}
mod client_templates;
pub(crate) mod clients;
mod drafts;
mod fulfilment;
mod history;
mod licence_summary {
    use serde_json::{Value, json};

    /// Keep the customer CLI summary projection in the verified registry operator.
    /// The caller supplies only the receipt fields already held in its private registry.
    pub(super) fn project(receipt: &Value, request: &Value) -> Option<Value> {
        let mut summary = json!({
            "action_id": request["action_id"],
            "draft_request_id": request["draft_request_id"],
            "action": request["action"],
            "tier": receipt["tier"],
            "installation_id": receipt["installation_id"],
            "release_commit": request["release_commit"],
            "limits": request["limits"],
            "issued_at": request["issued_at"],
            "starts_at": request["starts_at"],
            "expires_at": request["expires_at"],
            "grace_until": request["grace_until"],
            "approval": format!("ISSUE {}", receipt["approval_sha256"].as_str()?),
        });
        if let Some(recorded_at) = receipt["recorded_at"].as_str() {
            summary["recorded_at"] = json!(recorded_at);
            summary["licence_sha256"] = receipt.get("licence_sha256")?.clone();
        }
        Some(summary)
    }
}
mod ordered {
    use serde::de::{MapAccess, Visitor};
    use serde::ser::SerializeMap;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::collections::HashSet;
    use std::fmt;

    pub(super) struct Ordered<T>(pub(super) Vec<(String, T)>);

    fn index_key(key: &str) -> Option<u32> {
        if key == "0" {
            return Some(0);
        }
        if key.is_empty() || key.starts_with('0') || !key.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let value = key.parse::<u64>().ok()?;
        (value < u32::MAX as u64).then_some(value as u32)
    }

    impl<'de, T> Deserialize<'de> for Ordered<T>
    where
        T: Deserialize<'de>,
    {
        fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
        where
            D: Deserializer<'de>,
        {
            struct OrderedVisitor<T>(std::marker::PhantomData<T>);
            impl<'de, T> Visitor<'de> for OrderedVisitor<T>
            where
                T: Deserialize<'de>,
            {
                type Value = Ordered<T>;
                fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                    formatter.write_str("an object with unique string keys")
                }
                fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
                where
                    A: MapAccess<'de>,
                {
                    let mut entries = Vec::new();
                    let mut seen = HashSet::new();
                    while let Some((key, value)) = map.next_entry::<String, T>()? {
                        if !seen.insert(key.clone()) {
                            return Err(serde::de::Error::custom("duplicate object key"));
                        }
                        entries.push((key, value));
                    }
                    let mut ordered = Ordered(entries);
                    ordered.sort_keys();
                    Ok(ordered)
                }
            }
            deserializer.deserialize_map(OrderedVisitor(std::marker::PhantomData))
        }
    }

    impl<T: Serialize> Serialize for Ordered<T> {
        fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
        where
            S: Serializer,
        {
            let mut map = serializer.serialize_map(Some(self.0.len()))?;
            for (key, value) in &self.0 {
                map.serialize_entry(key, value)?;
            }
            map.end()
        }
    }

    impl<T> Ordered<T> {
        // JS enumerates canonical integer indices first, retaining insertion order otherwise.
        pub(super) fn sort_keys(&mut self) {
            self.0
                .sort_by_key(|(key, _)| index_key(key).unwrap_or(u32::MAX));
        }
    }
}
mod readiness;
mod runtime {
    //! Re-encode the schema in the original signing order. Reject duplicate
    //! fields, alternate encodings and trailing bytes before trusting the target.
    use super::{Digest, Sha256, Value, json};
    use serde::{Deserialize, Serialize};

    #[derive(Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    struct Envelope {
        version: u8,
        target: Target,
        signature: String,
    }
    #[derive(Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    struct Target {
        installation_id: String,
        edition: String,
        portal_origin: String,
        runtime_directory: String,
        source_revision: String,
    }

    // Match the handoff contract (RFC UUID versions 1-8 plus nil and max).
    // Serialize the typed target so the signing order never depends on map order.
    fn canonical_target(t: &Target) -> Option<String> {
        if !super::installation(&t.installation_id)
            || !matches!(
                t.edition.as_str(),
                "customer-managed" | "customer-self-hosted"
            )
            || t.portal_origin.encode_utf16().count() > 261
            || t.runtime_directory.encode_utf16().count() > 240
            || t.source_revision.len() != 40
            || !t
                .source_revision
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return None;
        }
        serde_json::to_string(t).ok()
    }

    pub(super) fn prepare(mut input: Value) -> Option<Value> {
        let t: Target = serde_json::from_value(input.get_mut("target")?.take()).ok()?;
        Some(json!({"wire":canonical_target(&t)?}))
    }

    pub(super) fn verify(input: &Value) -> Option<Value> {
        let wire = input["wire"].as_str()?;
        if wire.len() > 16384 {
            return None;
        }
        let envelope: Envelope = serde_json::from_str(wire).ok()?;
        let t = &envelope.target;
        let target = canonical_target(t)?;
        if envelope.version != 1
            || wire.strip_suffix('\n')? != serde_json::to_string(&envelope).ok()?
        {
            return None;
        }
        let contents = format!("Luminovia Academy Runtime Handoff v1\n{}", target);
        super::signature::check(
            input["public_key"].as_str()?,
            &envelope.signature,
            contents.as_bytes(),
        )?;
        Some(
            json!({"wire":target, "sha256":luminovia_domain::hex::encode_lower(&Sha256::digest(contents.as_bytes()))}),
        )
    }
}
pub(crate) mod runtime_profile;
pub(crate) mod sbom_build;
mod sbom_components;
mod sbom_packages;
mod sbom_trace {
    use std::collections::{BTreeMap, BTreeSet};

    pub(super) fn packages(
        trace: BTreeMap<String, Vec<String>>,
    ) -> Result<BTreeMap<String, Vec<String>>, String> {
        let mut packages = BTreeMap::<String, BTreeSet<String>>::new();
        for (file, sources) in trace {
            if file.is_empty()
                || file.contains('\\')
                || file.starts_with('/')
                || file
                    .split('/')
                    .any(|p| p.is_empty() || p == "." || p == "..")
            {
                return Err("Unsafe Academy dependency path.".into());
            }
            for source in sources {
                let parts: Vec<_> = source.split('/').collect();
                let Some(first) = parts.iter().position(|p| *p == "node_modules") else {
                    continue;
                };
                let Some(last) = parts.iter().rposition(|p| *p == "node_modules") else {
                    continue;
                };
                let Some(name) = parts.get(last + 1) else {
                    continue;
                };
                let end = last + if name.starts_with('@') { 3 } else { 2 };
                if end > parts.len() {
                    return Err("Unsafe Academy dependency path.".into());
                }
                let package: Vec<_> = parts[first + 1..end].to_vec();
                if package.iter().any(|p| {
                    p.is_empty()
                        || *p == "."
                        || *p == ".."
                        || !p
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"@_.-".contains(&b))
                }) {
                    return Err("Unsafe Academy dependency path.".into());
                }
                packages
                    .entry(package.join("/"))
                    .or_default()
                    .insert(file.clone());
            }
        }
        if packages.is_empty() {
            return Err("No rendered browser dependencies were found.".into());
        }
        Ok(packages
            .into_iter()
            .map(|(p, files)| (p, files.into_iter().collect()))
            .collect())
    }
}
mod sbom_workbox {
    use std::{
        collections::BTreeMap,
        fs,
        path::{Path, PathBuf},
    };

    pub(super) struct Worker {
        path: PathBuf,
        source: String,
    }

    /// Read Workbox's private source maps into the trace, but defer map deletion and
    /// worker rewriting until the rest of the SBOM has validated successfully.
    pub(super) fn collect(
        dist: &Path,
        trace: &mut BTreeMap<String, Vec<String>>,
    ) -> Result<Vec<Worker>, String> {
        let entries = fs::read_dir(dist).map_err(|_| "academy_sbom_workbox".to_owned())?;
        let mut names = entries
            .map(|entry| entry.map_err(|_| "academy_sbom_workbox".to_owned()))
            .collect::<Result<Vec<_>, _>>()?;
        names.sort_by_key(|entry| entry.file_name());
        let worker_names = names
            .into_iter()
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                let valid = name == "sw.js"
                    || name
                        .strip_prefix("workbox-")
                        .and_then(|tail| tail.strip_suffix(".js"))
                        .is_some_and(|hash| {
                            hash.len() == 8
                                && hash
                                    .bytes()
                                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                        });
                valid.then_some(name)
            })
            .collect::<Vec<_>>();
        let sw_uses_workbox = fs::read_to_string(dist.join("sw.js"))
            .ok()
            .is_some_and(|sw| sw.contains("workbox-"));
        let has_workbox = worker_names.iter().any(|name| name.starts_with("workbox-"));
        if sw_uses_workbox && !has_workbox {
            return Err("The browser delivery is missing its generated Workbox runtime.".into());
        }
        if !sw_uses_workbox && !has_workbox && !dist.join("sw.js.map").exists() {
            return Ok(Vec::new());
        }
        let mut workers = Vec::new();
        for name in worker_names {
            let path = dist.join(&name);
            let map_path = dist.join(format!("{name}.map"));
            let metadata = fs::symlink_metadata(&map_path)
                .map_err(|_| "The private Workbox module inventory is missing.".to_owned())?;
            if !metadata.is_file() || metadata.file_type().is_symlink() {
                return Err("The private Workbox module inventory is missing.".into());
            }
            #[derive(serde::Deserialize)]
            struct SourceMap {
                sources: Vec<String>,
            }
            let map: SourceMap = serde_json::from_str(&super::sbom_build::read_text(&map_path)?)
                .map_err(|_| "Invalid Workbox source map.")?;
            trace.insert(name, map.sources);
            let source = super::sbom_build::read_text(&path)?;
            let source = strip_map_reference(&source).to_owned();
            workers.push(Worker { path, source });
        }
        Ok(workers)
    }

    fn strip_map_reference(source: &str) -> &str {
        let Some(start) = source.rfind("\n//# sourceMappingURL=") else {
            return source;
        };
        let tail = &source[start + 1..];
        if tail.trim_end().contains('\n') {
            return source;
        }
        &source[..start + 1]
    }

    /// Publish validated worker files and remove their private maps without
    /// following destination symlinks.
    pub(super) fn finish(workers: Vec<Worker>) -> Result<(), String> {
        for worker in workers {
            let parent = worker
                .path
                .parent()
                .ok_or_else(|| "academy_sbom_workbox".to_owned())?;
            let metadata = fs::symlink_metadata(&worker.path)
                .map_err(|_| "academy_sbom_workbox".to_owned())?;
            if !metadata.is_file() || metadata.file_type().is_symlink() {
                return Err("academy_sbom_workbox".into());
            }
            let temp = super::sbom_build::stage(parent, &worker.source)?;
            temp.persist(&worker.path)
                .map_err(|_| "Cannot publish Academy worker.")?;
            let map_path = worker.path.with_extension("js.map");
            let map_meta =
                fs::symlink_metadata(&map_path).map_err(|_| "academy_sbom_workbox".to_owned())?;
            if !map_meta.is_file() || map_meta.file_type().is_symlink() {
                return Err("academy_sbom_workbox".into());
            }
            fs::remove_file(map_path).map_err(|_| "academy_sbom_workbox".to_owned())?;
        }
        Ok(())
    }
}
mod signature {
    //! Only a public SPKI key and canonical, unpadded base64url signature
    //! cross the operator boundary. Each caller defines its own signing domain.
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use ed25519_dalek::{Signature, VerifyingKey, pkcs8::DecodePublicKey};
    use serde_json::Value;

    pub(super) fn check(encoded: &str, signature: &str, message: &[u8]) -> Option<()> {
        if signature.len() != 86 || encoded.len() > 128 {
            return None;
        }
        let sig = URL_SAFE_NO_PAD.decode(signature).ok()?;
        let key = URL_SAFE_NO_PAD.decode(encoded).ok()?;
        if URL_SAFE_NO_PAD.encode(&sig) != signature || URL_SAFE_NO_PAD.encode(&key) != encoded {
            return None;
        }
        let key = VerifyingKey::from_public_key_der(&key).ok()?;
        key.verify_strict(message, &Signature::from_slice(&sig).ok()?)
            .ok()
    }

    pub(super) fn release(input: &Value) -> Option<()> {
        let manifest = input["manifest_sha256"].as_str()?;
        let licence = input["licence_sha256"].as_str()?;
        if !super::canonical_sha256(manifest) || !super::canonical_sha256(licence) {
            return None;
        }
        let message = format!("Luminovia Academy Browser Release v1\n{manifest}\n{licence}");
        check(
            input["public_key"].as_str()?,
            input["signature"].as_str()?,
            message.as_bytes(),
        )
    }
}
mod transition {
    use crate::academy_operator::planned_terms;
    use serde_json::{Value, json};

    // The caller projects parsed v1/v2 requests, including their original wire
    // spelling. Trials may be replayed but cannot be created through this command.
    pub(super) fn plan(
        receipt: &Value,
        r: &Value,
        previous: Option<&Value>,
        historical: bool,
    ) -> Option<Value> {
        let v1 = match r.get("version")?.as_u64()? {
            1 => true,
            2 => false,
            _ => return None,
        };
        let action = r.get("action")?.as_str()?;
        let trial = historical && v1;
        let adopting = action == "adopt-licensed" || trial && action == "adopt-trial";
        let issuing = action == "initial-licensed" || trial && action == "initial-trial";
        let approved = receipt.pointer("/draft/licence")?;
        let package = match r.get("lms_package") {
            None => "premium",
            Some(s) if !v1 && matches!(s.as_str(), Some("standard" | "premium")) => s.as_str()?,
            _ => return None,
        };
        if receipt.pointer("/draft/request_id")? != r.get("draft_request_id")?
            || r.get("action_id")? == r.get("draft_request_id")?
            || adopting == r.get("existing_licence_sha256")?.is_null()
        {
            return None;
        }
        if let Some(prev) = previous {
            // Both timestamps have the same validated UTC millisecond spelling.
            if (!historical && v1 && prev["tier"] == "trial")
                || !(action == "renew"
                    || trial && action == "convert-trial" && prev["tier"] == "trial")
                || r.get("preceding_licence_sha256")? != prev.get("licence_sha256")?
                || r["issued_at"].as_str()? <= prev["request"]["issued_at"].as_str()?
                || r["expires_at"].as_str()? <= prev["request"]["expires_at"].as_str()?
                || (prev["request"]["lms_package"] == "standard" && r.get("lms_package").is_none())
            {
                return None;
            }
        } else if !r.get("preceding_licence_sha256")?.is_null()
            || !(issuing || adopting)
            || (issuing
                && (r["release_commit"] != approved["release_commit"]
                    || r["limits"] != approved["limits"]))
            || approved.get("lms_package").is_some_and(|s| s != package)
        {
            return None;
        }
        let tier = match action {
            "renew" if v1 => previous?.get("tier")?.as_str()?,
            "initial-trial" | "adopt-trial" => "trial",
            _ => "licensed",
        };
        let module = if package == "standard" {
            "lms-standard"
        } else {
            "lms"
        };
        let terms = planned_terms(json!({
            "installation_id":receipt["installation_id"],"edition":receipt["draft"]["target"]["edition"],
            "release_commit":r["release_commit"],"issued_at":r["issued_at"],"starts_at":r["starts_at"],
            "expires_at":r["expires_at"],"grace_until":r["grace_until"],"modules":[module],"limits":r["limits"]
        }))?;
        Some(json!({"terms":terms,"tier":tier}))
    }
}
use luminovia_domain::upload_policy::canonical_sha256;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::{self, Read};

fn installation(id: &str) -> bool {
    if !luminovia_domain::identifiers::canonical_uuid(id) {
        return false;
    }
    let bytes = id.as_bytes();
    matches!(
        id,
        "00000000-0000-0000-0000-000000000000" | "ffffffff-ffff-ffff-ffff-ffffffffffff"
    ) || (matches!(bytes[14], b'1'..=b'8') && matches!(bytes[19], b'8' | b'9' | b'a' | b'b'))
}

fn approval(draft: &Value, domain: &str, wire: &str) -> Option<Value> {
    let parent = draft["approval_sha256"].as_str()?;
    if !canonical_sha256(parent) {
        return None;
    }
    let mut sha = Sha256::new();
    sha.update(format!(
        "Luminovia Academy {domain} Approval v1\n{parent}\n"
    ));
    sha.update(wire.as_bytes());
    Some(json!(luminovia_domain::hex::encode_lower(&sha.finalize())))
}

fn handoff(draft: &Value, wire: &str, plan: &Value) -> Option<Value> {
    let handoff = plan["handoff_sha256"].as_str()?;
    let licence = plan["licence_sha256"].as_str()?;
    if !canonical_sha256(handoff) || !canonical_sha256(licence) {
        return None;
    }
    let payload = format!(
        r#"{{"request":{wire},"handoff_sha256":"{handoff}","licence_sha256":"{licence}"}}"#
    );
    approval(draft, "Fulfilment", &payload)
}

fn licence(
    draft: &Value,
    wire: &str,
    request: &Value,
    previous: Option<&Value>,
    historical: bool,
) -> Option<Value> {
    let mut plan = transition::plan(draft, request, previous, historical)?;
    plan["approval_sha256"] = approval(draft, "Licence", wire)?;
    Some(plan)
}

fn evaluate(input: Value) -> Option<Value> {
    let mode = input["action"].as_str()?;
    match mode {
        "browser-manifest" => return browser_inventory::plan(&input),
        "browser-release" => return Some(json!({"verified":signature::release(&input).is_some()})),
        "handover-artifacts" => return fulfilment::artifacts(&input),
        "runtime-profile-target" => return runtime_profile::prepare(&input),
        "runtime-profile" => return runtime_profile::plan(&input),
        "runtime" => return runtime::verify(&input),
        "runtime-target" => return runtime::prepare(input),
        "drafts" | "draft-plan" | "verify-drafts" => return drafts::plan(&input),
        "licence-review" | "licence-history" | "licence-export" | "handover-state" => {
            return history::evaluate(&input);
        }
        "readiness" => return readiness::plan(&input),
        _ => {}
    }
    let draft = input.get("draft")?;
    let wire = input["wire"].as_str()?;
    let request: Value = serde_json::from_str(wire).ok()?;
    match mode {
        "licence" => licence(
            draft,
            wire,
            &request,
            input.get("previous").filter(|p| !p.is_null()),
            false,
        ),
        "fulfilment" => {
            let mut plan = fulfilment::plan(
                draft,
                &request,
                input.get("licence")?,
                input.get("artifacts")?,
            )?;
            plan["approval_sha256"] = handoff(draft, wire, &plan)?;
            Some(plan)
        }
        _ => None,
    }
}

pub(crate) fn run() -> Option<Value> {
    // Allow escaping of serialized requests within the 4 MiB registry.
    const MAX: u64 = 8 * 1024 * 1024;
    let mut bytes = Vec::new();
    io::stdin()
        .lock()
        .take(MAX + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX {
        return None;
    }
    evaluate(serde_json::from_slice(&bytes).ok()?)
}
