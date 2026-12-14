//! Content-addressed evidence. Releasing a changed version needs another explicit confirmation.
use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Bind {
    p_organisation_id: String,
    p_links: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Internal {
    external_id: String,
    sha256: String,
    document_version_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Link {
    sha256: String,
    document_version_id: String,
    release_to_lecturers: bool,
    #[serde(default)]
    confirm_current_version: bool,
}

fn refs(source: &Value) -> Result<Vec<Value>> {
    let mut files = array(source, "documents")?.to_vec();
    files.sort_by(|x, y| x["name"].as_str().cmp(&y["name"].as_str()));
    Ok(files)
}
async fn verify(db: &mut PgConnection, source: &Value, hash: &str, version: &str) -> Result<()> {
    if !validation::digest(hash) {
        return Err(BAD);
    }
    let size = array(source, "documents")?
        .iter()
        .find(|f| f["sha256"] == hash)
        .and_then(|f| f["bytes"].as_i64())
        .ok_or(BAD)?;
    sqlx::query("select d.id,v.id from private.block_file_docs d join private.block_file_versions v on v.document_id=d.id and v.id=d.current_version_id where v.id=$1::text::uuid and v.sha256=$2 and v.size_bytes=$3 for share of d,v")
 .bind(version).bind(hash).bind(size).fetch_optional(db).await?.ok_or(BAD)?;
    Ok(())
}
pub(super) async fn schedule(db: &mut PgConnection, p: Company) -> Result<Value> {
    manager(db).await?;
    let org = id(&p.p_organisation_id)?;
    let mut links = HashMap::new();
    for r in rows(db,"select source_key,external_id,sha256,document_id::text,document_version_id::text from private.block_internal_links where organisation_id=$1::text::uuid limit 50001",&org).await?{
 let key:(String,String,String)=(r.try_get(0)?,r.try_get(1)?,r.try_get(2)?);
 links.insert(key,(r.try_get::<String,_>(3)?,r.try_get::<String,_>(4)?));
 }
    let mut result = Vec::new();
    for r in rows(db,"select source_key,external_id,source::text from private.block_schedule where organisation_id=$1::text::uuid order by source->>'first_date',external_id limit 50001",&org).await?{
 let mut plan=decode(r.try_get(2)?)?;
 let mut files=refs(&plan)?;
 for item in &mut files{
 let found=links.get(&(r.try_get(0)?,r.try_get(1)?,text(item,"sha256")?.to_string()));
 item["document_id"]=json!(found.map(|x|&x.0));
 item["document_version_id"]=json!(found.map(|x|&x.1));
 }
 plan["documents"]=Value::Array(files);
 result.push(plan);
 }
    Ok(Value::Array(result))
}
pub(super) async fn bind(db: &mut PgConnection, p: Bind) -> Result<Value> {
    manager(db).await?;
    let org = id(&p.p_organisation_id)?;
    target(db, &org).await?;
    if canonical(&p.p_links).len() > 200000 {
        return Err(BAD);
    }
    let links: Vec<Internal> = serde_json::from_value(p.p_links).map_err(|_| BAD)?;
    if links.len() > 500 {
        return Err(BAD);
    }
    for entry in &links {
        if !validation::label(&entry.external_id, 160) {
            return Err(BAD);
        }
        let records:Vec<(String,String)>=sqlx::query_as("select source_key,source::text from private.block_bind_plan where organisation_id=$1::text::uuid and external_id=$2 limit 2 for share").bind(&org).bind(&entry.external_id).fetch_all(&mut *db).await?;
        let [(source, raw)] = records.as_slice() else {
            return Err(BAD);
        };
        let version = id(&entry.document_version_id)?;
        verify(db, &decode(raw)?, &entry.sha256, &version).await?;
        sqlx::query("insert into private.block_bind_links(organisation_id,source_key,external_id,sha256,document_version_id) values($1::text::uuid,$2,$3,$4,$5::text::uuid) on conflict(organisation_id,source_key,external_id,sha256) do update set document_version_id=excluded.document_version_id")
 .bind(&org).bind(source).bind(&entry.external_id).bind(&entry.sha256).bind(version).execute(&mut *db).await?;
    }
    audit(db, &org, "internal_documents", json!({"count":links.len()})).await?;
    schedule(
        db,
        Company {
            p_organisation_id: org,
        },
    )
    .await
}
pub(super) async fn attach(
    db: &mut PgConnection,
    key: &str,
    source: &Value,
    input: &Value,
) -> Result<()> {
    let links: Vec<Link> = serde_json::from_value(input.clone()).map_err(|_| BAD)?;
    if links.len() > 24 {
        return Err(BAD);
    }
    let mut seen = HashSet::new();
    for link in links {
        if !seen.insert(link.sha256.clone()) {
            return Err(BAD);
        }
        let version = id(&link.document_version_id)?;
        verify(db, source, &link.sha256, &version).await?;
        if link.release_to_lecturers && !link.confirm_current_version {
            sqlx::query("select job_id from private.block_edit_links where job_id=$1::text::uuid and sha256=$2 and document_version_id=$3::text::uuid and release_to_lecturers").bind(key).bind(&link.sha256).bind(&version).fetch_optional(&mut *db).await?.ok_or(BAD)?;
        }
        sqlx::query("insert into private.block_edit_links(job_id,sha256,document_version_id,release_to_lecturers) values($1::text::uuid,$2,$3::text::uuid,$4) on conflict(job_id,sha256) do update set document_version_id=excluded.document_version_id,release_to_lecturers=excluded.release_to_lecturers")
 .bind(key).bind(link.sha256).bind(version).bind(link.release_to_lecturers).execute(&mut *db).await?;
    }
    Ok(())
}

pub(super) async fn files(
    db: &mut PgConnection,
    key: &str,
    source: Option<&Value>,
) -> Result<Vec<Value>> {
    let records=rows(db,"select sha256,document_id::text,document_version_id::text,release_to_lecturers,name from private.block_links where job_id=$1::text::uuid order by name limit 50001",key).await?;
    if let Some(source) = source {
        let mut docs = refs(source)?;
        for file in &mut docs {
            let mut link = None;
            for r in &records {
                if file["sha256"] == r.try_get::<&str, _>(0)? {
                    link = Some(r);
                    break;
                }
            }
            file["document_id"] = json!(link.map(|r| r.try_get::<&str, _>(1)).transpose()?);
            file["document_version_id"] = json!(link.map(|r| r.try_get::<&str, _>(2)).transpose()?);
            file["release_to_lecturers"] = json!(
                link.map(|r| r.try_get::<bool, _>(3))
                    .transpose()?
                    .unwrap_or(false)
            );
        }
        Ok(docs)
    } else {
        records.iter().map(|r|Ok(json!({"document_id":r.try_get::<&str,_>(1)?,"document_version_id":r.try_get::<&str,_>(2)?,"name":r.try_get::<&str,_>(4)?}))).collect()
    }
}
