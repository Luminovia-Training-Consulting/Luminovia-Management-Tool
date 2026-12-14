use super::super::records::instant;
use super::*;

#[derive(Deserialize)]
#[serde(tag = "p_lookup", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Query {
    Companies {
        after: Option<String>,
        active: bool,
    },
    Zone {
        company: String,
    },
    Contacts {
        company: String,
        after: Option<String>,
    },
    Notes {
        company: String,
    },
    Memberships {
        user: String,
    },
    Intake {
        user: String,
    },
}

pub(super) async fn read(db: &mut PgConnection, q: Query) -> Result<Value> {
    let mut list = vec![];
    match q {
        Query::Companies { after, active } => {
            let rows=sqlx::query("select o.id::text,o.name,o.country,o.time_zone,o.industry,o.city,o.tags,o.archived_at::text
                from private.company_directory o where ($1::text is null or o.id>$1::text::uuid)
                and (not $2 or o.archived_at is null) order by o.id limit 250")
                .bind(after.as_deref().map(id).transpose()?).bind(active).fetch_all(db).await?;
            for row in rows {
                let mut item = json!({"id":row.try_get::<&str,_>("id")?,"name":row.try_get::<&str,_>("name")?});
                if !active {
                    for key in ["country", "time_zone", "industry", "city"] {
                        item[key] = json!(row.try_get::<Option<&str>, _>(key)?);
                    }
                    item["tags"] = json!(row.try_get::<Vec<String>, _>("tags")?);
                    item["archived_at"] = json!(
                        row.try_get::<Option<&str>, _>("archived_at")?
                            .map(instant)
                            .transpose()?
                    );
                }
                list.push(item);
            }
        }
        Query::Zone { company } => {
            let zone = sqlx::query_scalar::<_, String>(
                "select time_zone from private.company_directory
                where id=$1::text::uuid and archived_at is null",
            )
            .bind(id(&company)?)
            .fetch_optional(db)
            .await?;
            return Ok(json!(zone));
        }
        Query::Contacts { company, after } => {
            let rows=sqlx::query("select c.id::text,c.organisation_id::text,c.name,c.position,c.email,c.phone,c.notes,c.archived_at::text
                from private.company_directory_contacts c where organisation_id=$1::text::uuid
                and ($2::text is null or c.id>$2::text::uuid) order by c.id limit 250")
                .bind(id(&company)?).bind(after.as_deref().map(id).transpose()?).fetch_all(db).await?;
            for row in rows {
                let mut item = json!({"archived_at":row.try_get::<Option<&str>,_>("archived_at")?.map(instant).transpose()?});
                for key in [
                    "id",
                    "organisation_id",
                    "name",
                    "position",
                    "email",
                    "phone",
                    "notes",
                ] {
                    item[key] = json!(row.try_get::<Option<&str>, _>(key)?);
                }
                list.push(item);
            }
        }
        Query::Notes { company } => {
            let notes=sqlx::query_scalar::<_,String>("select private_notes from private.company_directory_notes where organisation_id=$1::text::uuid")
                .bind(id(&company)?).fetch_optional(db).await?;
            return Ok(json!(notes.unwrap_or_default()));
        }
        Query::Memberships { user } => {
            let ids = sqlx::query_scalar::<_, String>(
                "select organisation_id::text from private.company_directory_memberships
                where user_id=$1::text::uuid order by organisation_id limit 10001",
            )
            .bind(id(&user)?)
            .fetch_all(db)
            .await?;
            if ids.len() > 10000 {
                return Err(ReadError::TooLarge);
            }
            list.extend(
                ids.into_iter()
                    .map(|organisation_id| json!({"organisation_id":organisation_id})),
            );
        }
        Query::Intake { user } => {
            let companies=sqlx::query_as::<_,(String,String)>("select c.id::text,c.name from private.framework_companies c
                where c.listed and auth.uid()=$1::text::uuid and exists(select from private.company_directory_memberships m
                  where m.organisation_id=c.id and m.user_id=auth.uid()) order by c.name,c.id limit 10001")
                .bind(id(&user)?).fetch_all(db).await?;
            if companies.len() > 10000 {
                return Err(ReadError::TooLarge);
            }
            list.extend(
                companies
                    .into_iter()
                    .map(|(id, name)| json!({"id":id,"name":name})),
            );
        }
    }
    Ok(Value::Array(list))
}
