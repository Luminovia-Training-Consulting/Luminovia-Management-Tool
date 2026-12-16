//! Only the signed-in user can read their role list. Looking up another
//! account requires the corresponding management grant for each projection.
use super::super::records::instant;
use super::*;

#[derive(Deserialize)]
#[serde(tag = "p_lookup", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Query {
    Roles {
        user: String,
    },
    Profile {
        user: String,
        details: bool,
    },
    Expertise {
        user: String,
        after: Option<String>,
    },
    Topics {
        after: Option<String>,
        parents: bool,
    },
}
fn key(value: &str) -> Result<String> {
    parse_uuid_bytes(value).map_err(|_| BAD)?;
    Ok(value.to_ascii_lowercase())
}

pub(super) async fn read(db: &mut PgConnection, q: Query) -> Result<Value> {
    let mut list = Vec::new();
    match q {
        Query::Roles { user } => {
            let roles = crate::invoice_repository::projection_dao::directory_roles_for_user_id(
                &key(&user)?,
            )
            .scalar_all::<String>(db)
            .await?;
            return Ok(json!(roles));
        }
        Query::Profile { user, details } => {
            let Some(r) =
                crate::invoice_repository::projection_dao::directory_people_for_id(&key(&user)?)
                    .row_optional(db)
                    .await?
            else {
                return Ok(Value::Null);
            };
            let mut profile = json!({"id":r.try_get::<&str,_>("id")?,"display_name":r.try_get::<&str,_>("display_name")?,"active":r.try_get::<bool,_>("active")?});
            if details {
                for field in [
                    "luminovia_user_id",
                    "bio_de",
                    "bio_en",
                    "phone",
                    "time_zone",
                    "locale",
                ] {
                    profile[field] = json!(r.try_get::<Option<&str>, _>(field)?);
                }
            }
            return Ok(profile);
        }
        Query::Expertise { user, after } => {
            let rows=sqlx::query("select user_id::text,topic_id::text,verified,valid_until::text from private.directory_skills s
                where user_id=$1::text::uuid and ($2::text is null or s.topic_id>$2::text::uuid) order by s.topic_id limit 500")
                .bind(key(&user)?).bind(after.as_deref().map(key).transpose()?).fetch_all(db).await?;
            for r in rows {
                list.push(json!({"user_id":r.try_get::<&str,_>("user_id")?,"topic_id":r.try_get::<&str,_>("topic_id")?,
                    "verified":r.try_get::<bool,_>("verified")?,
                    "valid_until":r.try_get::<Option<&str>,_>("valid_until")?.map(instant).transpose()?}));
            }
        }
        Query::Topics { after, parents } => {
            let rows=sqlx::query("select id::text,label_de,label_en,kind,parent_id::text,aliases,archived_at::text,version,description_de,description_en
                from private.directory_topics t where $1::text is null or t.id>$1::text::uuid order by t.id limit 500")
                .bind(after.as_deref().map(key).transpose()?).fetch_all(db).await?;
            for r in rows {
                let mut topic = json!({"id":r.try_get::<&str,_>("id")?,"label_de":r.try_get::<&str,_>("label_de")?,
                    "label_en":r.try_get::<&str,_>("label_en")?,
                    "archived_at":r.try_get::<Option<&str>,_>("archived_at")?.map(instant).transpose()?});
                if !parents {
                    for field in ["kind", "parent_id", "description_de", "description_en"] {
                        topic[field] = json!(r.try_get::<Option<&str>, _>(field)?);
                    }
                    topic["aliases"] = json!(r.try_get::<Vec<String>, _>("aliases")?);
                    topic["version"] = json!(r.try_get::<i32, _>("version")?);
                }
                list.push(topic);
            }
        }
    }
    Ok(Value::Array(list))
}
