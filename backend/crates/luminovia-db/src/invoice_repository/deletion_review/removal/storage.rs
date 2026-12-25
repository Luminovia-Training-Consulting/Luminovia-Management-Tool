use super::*;
use reqwest::{Client, StatusCode, Url, header::HeaderValue};
use std::time::Duration;

pub(in crate::invoice_repository::deletion_review) use luminovia_domain::deletion_worker::BUCKETS;

/// Reject manifests that the executor could not safely consume before
/// creating any fences or deactivating an account. Measure the JSONB text
/// representation that the executor will actually read after commit.
pub(in crate::invoice_repository::deletion_review) fn planned_objects(
    paths: &[String],
) -> Result<String> {
    use crate::invoice_repository::canonical::canonical;
    if paths.len() > LIMIT / BUCKETS.len() {
        return Err(ReadError::TooLarge);
    }
    let mut unique = BTreeSet::new();
    for path in paths {
        validate_path(path)?;
        if !unique.insert(path) {
            return Err(CHANGED);
        }
    }
    let mut objects = String::from("[");
    for bucket in BUCKETS {
        for path in paths {
            if objects.len() > 1 {
                objects.push_str(", ");
            }
            objects.push_str(&canonical(&json!({"bucket":bucket,"path":path})));
            if objects.len() >= BYTES {
                return Err(ReadError::TooLarge);
            }
        }
    }
    objects.push(']');
    Ok(objects)
}

/// Fixed Storage API origin and a dedicated, bucket-scoped token. Neither is
/// supplied by the request. Redirects and HTTP proxy discovery are disabled.
pub struct ObjectStorage(Option<StorageApi>);
struct StorageApi {
    api: Url,
    client: Client,
    token: HeaderValue,
    api_key: HeaderValue,
}
/// Check the pinned Storage role, closed policy and private bucket state
/// before accepting a new operation.
pub async fn verify_storage(db: &mut PgConnection) -> Result<()> {
    let buckets = crate::invoice_repository::projection_dao::removal_storage_buckets()
        .record_all::<(String, Option<bool>, Option<String>)>(&mut *db)
        .await?;
    if !buckets.iter().map(|row| row.0.as_str()).eq(BUCKETS)
        || buckets.iter().any(|(_, public, state)| {
            public.unwrap_or(false) || state.as_deref().is_some_and(|v| v != "DISABLED")
        })
    {
        return Err(DENIED);
    }
    let rows = policy_dao::storage_settings(db).await?;
    if rows.len() != 6 {
        return Err(DENIED);
    }
    for (name, cmd, open, filter, check) in rows {
        let (expected, permissive) = match name.as_str() {
            "native_removal_read" => ("r", true),
            "native_removal_read_limit" => ("r", false),
            "native_removal_delete" => ("d", true),
            "native_removal_delete_limit" => ("d", false),
            "native_removal_block_insert" => ("a", false),
            "native_removal_block_update" => ("w", false),
            _ => return Err(DENIED),
        };
        let matched = match expected {
            "a" => filter.is_none() && check.as_deref() == Some("false"),
            "w" => filter.as_deref() == Some("false") && check.as_deref() == Some("false"),
            _ => {
                check.is_none()
                    && filter.as_ref().is_some_and(|s| {
                        s.contains("removal_storage_access")
                            && (expected != "d" || s.contains("removable"))
                    })
            }
        };
        if cmd != expected || open != permissive || !matched {
            return Err(DENIED);
        }
    }
    Ok(())
}

fn parse_origin(origin: &str) -> Result<Url> {
    let api = Url::parse(origin).map_err(|_| BAD)?;
    if api.scheme() != "https"
        || api.host_str().is_none()
        || !matches!(api.path(), "/" | "/backend/")
        || !api.username().is_empty()
        || api.password().is_some()
        || api.query().is_some()
        || api.fragment().is_some()
    {
        return Err(BAD);
    }
    Ok(api)
}

fn build_url(base: &Url, item: &DeletionObject, info: bool) -> Result<Url> {
    validate(item)?;
    let mut url = base.clone();
    let has_backend_prefix = url.path() == "/backend/";
    let mut path = url.path_segments_mut().map_err(|_| BAD)?;
    if has_backend_prefix {
        path.clear().extend(["backend", "storage", "v1", "object"]);
    } else {
        path.clear().extend(["storage", "v1", "object"]);
    }
    if info {
        path.push("info");
    }
    path.push(&item.bucket).extend(item.path.split('/'));
    drop(path);
    Ok(url)
}

impl ObjectStorage {
    /// Templates never own storage objects. Do not mount a token or construct
    /// an HTTP client. A non-empty object manifest must fail closed.
    pub fn templates() -> Result<Self> {
        preflight::enabled()?;
        templates_only().then_some(Self(None)).ok_or(DENIED)
    }

    pub fn new(origin: &str, token: &str, api_key: &str) -> Result<Self> {
        preflight::enabled()?;
        if templates_only() {
            return Err(DENIED);
        }
        let api = parse_origin(origin)?;
        if token.trim().is_empty() || api_key.trim().is_empty() {
            return Err(BAD);
        }
        let mut token = HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| BAD)?;
        let mut api_key = HeaderValue::from_str(api_key).map_err(|_| BAD)?;
        token.set_sensitive(true);
        api_key.set_sensitive(true);
        let client = Client::builder()
            .no_proxy()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(12))
            .build()
            .map_err(|_| ReadError::Unavailable)?;
        Ok(Self(Some(StorageApi {
            api,
            client,
            token,
            api_key,
        })))
    }
    fn url(&self, item: &DeletionObject, info: bool) -> Result<Url> {
        build_url(&self.0.as_ref().ok_or(DENIED)?.api, item, info)
    }
    async fn call(
        &self,
        scope: &Permit<'_>,
        item: &DeletionObject,
        info: bool,
    ) -> Result<reqwest::Response> {
        let api = self.0.as_ref().ok_or(DENIED)?;
        let url = self.url(item, info)?;
        let req = if info {
            api.client.get(url)
        } else {
            api.client.delete(url)
        };
        let mut permit = HeaderValue::from_str(scope.permit()).map_err(|_| BAD)?;
        permit.set_sensitive(true);
        req.header("apikey", api.api_key.clone())
            .header("authorization", api.token.clone())
            .header("x-luminovia-removal-operation", scope.operation_id())
            .header("x-luminovia-removal-permit", permit)
            .send()
            .await
            .map_err(|_| ReadError::Unavailable)
    }
    pub(super) async fn remove(&self, scope: &Permit<'_>, item: &DeletionObject) -> Result<()> {
        if self.absent(scope, item).await? {
            return Ok(());
        }
        let result = self.call(scope, item, false).await?;
        if result.status().is_success() {
            Ok(())
        } else {
            Err(ReadError::Unavailable)
        }
    }
    pub(super) async fn absent(&self, scope: &Permit<'_>, item: &DeletionObject) -> Result<bool> {
        let mut response = self.call(scope, item, true).await?;
        if response.status().is_success() {
            return Ok(false);
        }
        if !matches!(
            response.status(),
            StatusCode::NOT_FOUND | StatusCode::BAD_REQUEST
        ) {
            return Err(ReadError::Unavailable);
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| ReadError::Unavailable)? {
            if chunk.len() > 8192 - body.len() {
                return Err(ReadError::Unavailable);
            }
            body.extend_from_slice(&chunk);
        }
        let payload: Value = serde_json::from_slice(&body).map_err(|_| ReadError::Unavailable)?;
        if payload.get("code").and_then(Value::as_str) == Some("NoSuchKey") {
            Ok(true)
        } else {
            Err(ReadError::Unavailable)
        }
    }
}
pub(super) fn validate(item: &DeletionObject) -> Result<()> {
    item.valid().then_some(()).ok_or(INVALID)
}

fn validate_path(path: &str) -> Result<()> {
    luminovia_domain::deletion_worker::valid_path(path)
        .then_some(())
        .ok_or(INVALID)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_item() -> DeletionObject {
        DeletionObject {
            bucket: BUCKETS[0].to_owned(),
            path: "folder/file.pdf".to_owned(),
        }
    }

    #[test]
    fn accepts_root_and_backend_origins_and_preserves_prefix() {
        let root = parse_origin("https://example.supabase.co/").unwrap();
        assert_eq!(
            build_url(&root, &sample_item(), false).unwrap().as_str(),
            "https://example.supabase.co/storage/v1/object/portal-clean/folder/file.pdf"
        );
        assert_eq!(
            build_url(&root, &sample_item(), true).unwrap().as_str(),
            "https://example.supabase.co/storage/v1/object/info/portal-clean/folder/file.pdf"
        );

        let selfhost = parse_origin("https://cms.luminovia.org/backend/").unwrap();
        assert_eq!(
            build_url(&selfhost, &sample_item(), false)
                .unwrap()
                .as_str(),
            "https://cms.luminovia.org/backend/storage/v1/object/portal-clean/folder/file.pdf"
        );
        assert_eq!(
            build_url(&selfhost, &sample_item(), true).unwrap().as_str(),
            "https://cms.luminovia.org/backend/storage/v1/object/info/portal-clean/folder/file.pdf"
        );
    }

    #[test]
    fn rejects_invalid_storage_origins() {
        for bad in [
            "http://cms.luminovia.org/backend/",
            "https://cms.luminovia.org/other/",
            "https://cms.luminovia.org/backend",
            "https://cms.luminovia.org/backend/?x=1",
        ] {
            assert!(parse_origin(bad).is_err(), "{bad}");
        }
    }
}
