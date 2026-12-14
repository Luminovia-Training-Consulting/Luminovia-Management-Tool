use super::*;
use reqwest::{Client, StatusCode, Url, header::HeaderValue};
use std::time::Duration;

pub(in crate::invoice_repository::deletion_review) const BUCKETS: [&str; 2] =
    ["portal-clean", "portal-quarantine"];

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
pub struct ObjectStorage {
    api: Url,
    client: Client,
    token: HeaderValue,
    api_key: HeaderValue,
}
/// Check the pinned Storage role, closed policy and private bucket state
/// before accepting a new operation.
pub async fn verify_storage(db: &mut PgConnection) -> Result<()> {
    let buckets = sqlx::query_as::<_, (String, Option<bool>, Option<String>)>(
        "select id,public,versioning_status from private.removal_storage_buckets order by id",
    )
    .fetch_all(&mut *db)
    .await?;
    if !buckets.iter().map(|row| row.0.as_str()).eq(BUCKETS)
        || buckets.iter().any(|(_, public, state)| {
            public.unwrap_or(false) || state.as_deref().is_some_and(|v| v != "DISABLED")
        })
    {
        return Err(DENIED);
    }
    sqlx::query("select r.oid from pg_roles r join pg_auth_members m on m.roleid=r.oid and m.member='supabase_storage_admin'::regrole
      where r.rolname='luminovia_removal_storage' and m.set_option and not (m.inherit_option or m.admin_option)
        and not (r.rolcanlogin or r.rolinherit or r.rolsuper or r.rolcreaterole or r.rolcreatedb or r.rolreplication or r.rolbypassrls)
        and not exists(select from pg_auth_members other where other.member=r.oid or (other.roleid=r.oid and other.member<>m.member))
        and not has_table_privilege(r.oid,'storage.objects','INSERT,UPDATE,TRUNCATE,TRIGGER')
        and has_table_privilege(r.oid,'storage.objects','SELECT') and has_table_privilege(r.oid,'storage.objects','DELETE')
        and exists(select from pg_class where oid='storage.objects'::regclass and relrowsecurity)
        and has_column_privilege(session_user,'private.native_removal_storage_permits','permit_id','INSERT')
        and has_column_privilege(session_user,'private.native_removal_storage_permits','bucket','INSERT')
        and has_column_privilege(session_user,'private.native_removal_storage_permits','path','INSERT')").fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let rows=sqlx::query_as::<_,(String,String,bool,Option<String>,Option<String>)>("select polname::text,polcmd::text,polpermissive,pg_get_expr(polqual,polrelid),pg_get_expr(polwithcheck,polrelid)
      from pg_policy where polrelid='storage.objects'::regclass and starts_with(polname,'native_removal_')
      and polroles=array['luminovia_removal_storage'::regrole::oid] limit 7").fetch_all(db).await?;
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

impl ObjectStorage {
    pub fn new(origin: &str, token: &str, api_key: &str) -> Result<Self> {
        preflight::enabled()?;
        let api = Url::parse(origin).map_err(|_| BAD)?;
        if api.scheme() != "https"
            || api.host_str().is_none()
            || api.path() != "/"
            || !api.username().is_empty()
            || api.password().is_some()
            || api.query().is_some()
            || api.fragment().is_some()
            || token.trim().is_empty()
            || api_key.trim().is_empty()
        {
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
        Ok(Self {
            api,
            client,
            token,
            api_key,
        })
    }
    fn url(&self, item: &DeletionObject, info: bool) -> Result<Url> {
        validate(item)?;
        let mut url = self.api.clone();
        let mut path = url.path_segments_mut().map_err(|_| BAD)?;
        path.clear().extend(["storage", "v1", "object"]);
        if info {
            path.push("info");
        }
        path.push(&item.bucket).extend(item.path.split('/'));
        drop(path);
        Ok(url)
    }
    async fn call(
        &self,
        scope: &Permit<'_>,
        item: &DeletionObject,
        info: bool,
    ) -> Result<reqwest::Response> {
        let url = self.url(item, info)?;
        let req = if info {
            self.client.get(url)
        } else {
            self.client.delete(url)
        };
        let mut permit = HeaderValue::from_str(scope.permit()).map_err(|_| BAD)?;
        permit.set_sensitive(true);
        req.header("apikey", self.api_key.clone())
            .header("authorization", self.token.clone())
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
        if response.status() != StatusCode::NOT_FOUND {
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
    if !BUCKETS.contains(&item.bucket.as_str()) {
        return Err(INVALID);
    }
    validate_path(&item.path)
}

fn validate_path(path: &str) -> Result<()> {
    if path.encode_utf16().count() > 1024
        || path.split('/').any(|p| {
            matches!(p, "" | "." | "..")
                || p.chars()
                    .any(|c| c.is_control() || matches!(c, '\\' | '%' | '?' | '#'))
        })
    {
        return Err(INVALID);
    }
    Ok(())
}
