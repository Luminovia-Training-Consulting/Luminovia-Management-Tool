//! Only attach the exact, clean upload reviewed by this user. No file data
//! crosses the command service, and an attachment cannot be silently replaced.
use super::{
    BAD, DENIED, Deserialize, Import, PgConnection, Result, Row, id, json, targets::Target,
    write::audit,
};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Material {
    version_id: String,
    sha256: String,
    audience: String,
    category: String,
}
impl Material {
    fn upload_key(&self, request: &str, name: &str, mime: &str, position: Option<usize>) -> String {
        let prefix = if position.is_some() {
            "course-json-material-v2"
        } else {
            "course-json-material-v1"
        };
        let mut hash = Sha256::new().chain_update(prefix);
        for field in [request, &self.audience, name, mime, &self.sha256] {
            hash.update([0]);
            hash.update(field);
        }
        if let Some(position) = position {
            hash.update([0]);
            hash.update(position.to_string());
        }
        let mut key = hash.finalize();
        key[6] = (key[6] & 0x0f) | 0x80;
        key[8] = (key[8] & 0x3f) | 0x80;
        let mut raw = String::with_capacity(36);
        const HEX: &[u8; 16] = b"0123456789abcdef";
        for (i, &byte) in key[..16].iter().enumerate() {
            if matches!(i, 4 | 6 | 8 | 10) {
                raw.push('-');
            }
            raw.push(HEX[usize::from(byte >> 4)] as char);
            raw.push(HEX[usize::from(byte & 15)] as char);
        }
        raw
    }
}
impl Import {
    pub(super) async fn attach(&self, db: &mut PgConnection, target: &Target) -> Result<()> {
        if self.data.materials.is_empty() {
            return Ok(());
        }
        let mut keys = BTreeSet::new();
        let mut selected = BTreeMap::new();
        for (index, m) in self.data.materials.iter().enumerate() {
            let version = id(&m.version_id)?;
            if !keys.insert((version.clone(), &m.audience))
                || m.sha256.len() != 64
                || !m
                    .sha256
                    .bytes()
                    .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
                || !matches!(m.category.as_str(), "report" | "material")
                || !matches!(
                    m.audience.as_str(),
                    "staff" | "client" | "participants" | "all" | "job_before" | "job_after"
                )
                || (m.audience.starts_with("job_") && m.category != "material")
            {
                return Err(BAD);
            }
            selected
                .entry(version)
                .or_insert_with(Vec::new)
                .push((index + 1, m));
        }
        let rows=sqlx::query("select d.id::text,d.current_version_id::text,d.client_id::text as document_key,d.uploaded_by=auth.uid() as own,
            v.client_id::text,v.original_name,v.mime_type,v.sha256,v.size_bytes,s.id is not null as staged
            from private.import_uploads d join private.import_versions v on v.id=d.current_version_id and v.document_id=d.id
            left join private.import_staged s on s.id=v.id
            where d.scope='personal' and d.current_version_id=any($1::text[]::uuid[]) order by d.id for update of d")
            .bind(selected.keys().cloned().collect::<Vec<_>>()).fetch_all(&mut *db).await?;
        if rows.len() != selected.len() {
            return Err(DENIED);
        }
        let mut total = 0_i64;
        for row in rows {
            let version: &str = row.try_get("current_version_id")?;
            let group = selected.remove(version).ok_or(DENIED)?;
            let bytes: i64 = row.try_get("size_bytes")?;
            if !(1..=10485760).contains(&bytes) {
                return Err(DENIED);
            }
            let separate = group.len() == 1;
            for (position, file) in group {
                total += bytes;
                if total > 25165824 {
                    return Err(BAD);
                }
                if row.try_get::<Option<&str>, _>("sha256")? != Some(&file.sha256) {
                    return Err(DENIED);
                }
                if file.audience.starts_with("job_") {
                    let Some(key) = row.try_get::<Option<&str>, _>("client_id")? else {
                        return Err(DENIED);
                    };
                    let name: &str = row.try_get("original_name")?;
                    let mime: &str = row.try_get("mime_type")?;
                    if !separate
                        || !row.try_get::<bool, _>("staged")?
                        || !row.try_get::<bool, _>("own")?
                        || row.try_get::<Option<&str>, _>("document_key")? != Some(key)
                        || ![None, Some(position)]
                            .into_iter()
                            .any(|at| file.upload_key(&self.request, name, mime, at) == key)
                    {
                        return Err(DENIED);
                    }
                    let changed=sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_IMPORT_UPLOADS)
                        .bind(&file.audience).bind(&target.job).bind(row.try_get::<&str,_>("id")?).bind(version).execute(&mut *db).await?;
                    if changed.rows_affected() != 1 {
                        return Err(DENIED);
                    }
                } else {
                    crate::invoice_repository::course_ownership::sharing(db, &target.run, version)
                        .await?;
                    let resource: String =
                        sqlx::query_scalar(crate::activity_facts_sql::IMPORT_FILE)
                            .bind(&target.run)
                            .bind(version)
                            .bind(&file.audience)
                            .bind(&file.category)
                            .fetch_one(&mut *db)
                            .await?;
                    crate::invoice_repository::course_ownership::shared(db).await?;
                    audit(
                        db,
                        "course.resource_share",
                        &resource,
                        json!({"run_id":target.run,"ownership_kind":"staff","version_id":version}),
                    )
                    .await?;
                }
            }
        }
        Ok(())
    }
}
