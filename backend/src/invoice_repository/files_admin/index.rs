//! Keyset pages and exact matches for the browser. Preserve microseconds at
//! page boundaries. Never expose the storage path or another user's retry key.
use super::super::period::{stamp, utc};
use super::*;
use sqlx::{Row, postgres::PgRow};

#[derive(Deserialize)]
#[serde(tag = "p_lookup", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Query {
    Page {
        owner: Option<String>,
        kind: Option<String>,
        job: Option<String>,
        before_at: Option<String>,
        before_id: Option<String>,
    },
    Documents {
        ids: Vec<String>,
    },
    Versions {
        document: String,
        version: Option<String>,
        before: Option<i32>,
    },
    Pdfs {
        ids: Vec<String>,
    },
    JobPdf {
        job: String,
        sha256: String,
    },
    OwnPdf {
        owner: String,
        sha256: String,
        bytes: i64,
    },
    Retry {
        owner: String,
        client: String,
        scope: String,
    },
}
fn keys(items: Vec<String>) -> Result<Vec<String>> {
    if !(1..=50).contains(&items.len()) {
        return Err(BAD);
    }
    items.iter().map(|x| id(x)).collect()
}
fn hash(s: String) -> Result<String> {
    if super::super::file_worker::digest(&s) {
        Ok(s)
    } else {
        Err(BAD)
    }
}
fn time(row: &PgRow) -> Result<String> {
    Ok(utc(stamp(row.try_get("created_at")?)?))
}

pub(super) fn document(row: &PgRow) -> Result<Value> {
    let mut out = json!({"size_bytes":row.try_get::<i64,_>("size_bytes")?,"created_at":time(row)?,"deleted_at":null});
    for field in [
        "id",
        "owner_id",
        "uploaded_by",
        "scope",
        "kind",
        "room_id",
        "job_id",
        "original_name",
        "mime_type",
        "status",
        "current_version_id",
    ] {
        out[field] = json!(row.try_get::<Option<&str>, _>(field)?);
    }
    Ok(out)
}

macro_rules! columns { ($filter:literal)=>{concat!("select id::text,owner_id::text,uploaded_by::text,scope,kind,room_id::text,job_id::text,
    original_name,mime_type,size_bytes,status,current_version_id::text,created_at::text from private.filing_catalog d",$filter)}; }

pub(super) async fn read(db: &mut PgConnection, q: Query) -> Result<Value> {
    require(db, crate::invoice_repository::row_dao::filing_actor()).await?;
    let rows = match q {
        Query::Page {
            owner,
            kind,
            job,
            before_at,
            before_id,
        } => {
            let page = Cursor::new(before_at, before_id, 250, 250)?;
            if kind
                .as_ref()
                .is_some_and(|s| s.len() > 64 || s.contains('\0'))
            {
                return Err(BAD);
            }
            sqlx::query(columns!(" where ($1::text is null or d.owner_id=$1::text::uuid)
                 and ($2::text is null or d.kind=$2) and ($3::text is null or d.job_id=$3::text::uuid)
                 and ($4::text is null or (d.created_at,d.id)<($4::text::timestamptz,$5::text::uuid))
                 order by d.created_at desc,d.id desc limit 250"))
                .bind(owner.as_deref().map(id).transpose()?).bind(kind).bind(job.as_deref().map(id).transpose()?)
                .bind(page.at).bind(page.key).fetch_all(db).await?
        }
        Query::Documents { ids } => {
            sqlx::query(columns!(
                " where d.id=any($1::text[]::uuid[]) order by d.id"
            ))
            .bind(keys(ids)?)
            .fetch_all(db)
            .await?
        }
        Query::Versions {
            document,
            version,
            before,
        } => {
            if version.is_some() && before.is_some() {
                return Err(BAD);
            }
            let rows=sqlx::query("select id::text,version,status,created_at::text,original_name,sha256 from private.filing_versions
                where document_id=$1::text::uuid and ($2::text is null or id=$2::text::uuid)
                and ($3::integer is null or version<$3) order by version desc limit 250")
                .bind(id(&document)?).bind(version.as_deref().map(id).transpose()?).bind(before).fetch_all(db).await?;
            let mut out = Vec::with_capacity(rows.len());
            for r in rows {
                out.push(json!({"id":r.try_get::<&str,_>("id")?,"version":r.try_get::<i32,_>("version")?,
                    "status":r.try_get::<&str,_>("status")?,"created_at":time(&r)?,
                    "original_name":r.try_get::<&str,_>("original_name")?,"sha256":r.try_get::<Option<&str>,_>("sha256")?}));
            }
            return Ok(Value::Array(out));
        }
        Query::Pdfs { ids } => {
            let pairs=sqlx::query_as::<_,(String,String)>("select id::text,document_id::text from private.filing_versions
                where id=any($1::text[]::uuid[]) and status='clean' and mime_type='application/pdf'")
                .bind(keys(ids)?).fetch_all(db).await?;
            return Ok(Value::Array(
                pairs
                    .into_iter()
                    .map(|(id, document_id)| json!({"id":id,"document_id":document_id}))
                    .collect(),
            ));
        }
        Query::JobPdf { job, sha256 } => {
            let candidates=sqlx::query_as::<_,(String,String)>("select id::text,document_id::text from private.filing_versions v
                where job_id=$1::text::uuid and sha256=$2 and status='clean' and mime_type='application/pdf'")
                .bind(id(&job)?).bind(hash(sha256)?).fetch_all(db).await?;
            let pair = candidates.into_iter().min_by(|a, b| a.0.cmp(&b.0));
            return Ok(json!(pair.map(
                |(id, document_id)| json!({"id":id,"document_id":document_id})
            )));
        }
        Query::OwnPdf {
            owner,
            sha256,
            bytes,
        } => {
            if bytes < 1 {
                return Err(BAD);
            }
            let versions=sqlx::query_as::<_,(String,String)>("select document_id::text,id::text from private.filing_versions
                where owner_id=auth.uid() and owner_id=$1::text::uuid and sha256=$2 and size_bytes=$3
                and scope='personal' and kind='material' and document_status='clean' and current_version_id=id
                and status='clean' and mime_type='application/pdf'")
                .bind(id(&owner)?).bind(hash(sha256)?).bind(bytes).fetch_all(db).await?;
            let version = versions
                .into_iter()
                .min_by(|a, b| a.0.cmp(&b.0))
                .map(|(_, id)| id);
            return Ok(json!(version));
        }
        Query::Retry {
            owner,
            client,
            scope,
        } => {
            if !matches!(scope.as_str(), "job_before" | "job_after") {
                return Err(BAD);
            }
            let versions = sqlx::query_scalar::<_, Option<String>>(
                "select current_version_id::text from private.filing_catalog
                where owner_id=auth.uid() and owner_id=$1::text::uuid and client_id=$2::text::uuid
                and scope=$3 and kind='material' and status='clean' limit 2",
            )
            .bind(id(&owner)?)
            .bind(id(&client)?)
            .bind(scope)
            .fetch_all(db)
            .await?;
            if versions.len() > 1 {
                return Err(STALE);
            }
            return Ok(json!(versions.into_iter().next().flatten()));
        }
    };
    Ok(Value::Array(
        rows.iter().map(document).collect::<Result<_>>()?,
    ))
}
