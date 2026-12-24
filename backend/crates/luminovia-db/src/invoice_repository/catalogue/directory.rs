use super::super::records::instant;
use super::*;
mod wire_read_dao;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "OrganisationDirectoryInput"))]
#[serde(tag = "p_lookup", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Query {
    Companies {
        #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
        after: Option<String>,
        active: bool,
    },
    Zone {
        company: String,
    },
    Contacts {
        company: String,
        #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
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
            let validated_after = after.as_deref().map(id).transpose()?;
            let rows = wire_read_dao::companies(db, validated_after.as_deref(), active).await?;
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
                    for key in [
                        "contact_count",
                        "active_course_count",
                        "active_order_count",
                        "active_contract_count",
                        "member_count",
                    ] {
                        if let Some(value) = row.try_get::<Option<i64>, _>(key)? {
                            item[key] = json!(value);
                        }
                    }
                    for key in ["primary_contact_email", "primary_contact_name"] {
                        if let Some(value) = row.try_get::<Option<&str>, _>(key)? {
                            item[key] = json!(value);
                        }
                    }
                    if let Some(value) = row.try_get::<Option<bool>, _>("lms_enabled")? {
                        item["lms_enabled"] = json!(value);
                    }
                }
                list.push(item);
            }
        }
        Query::Zone { company } => {
            let zone = wire_read_dao::zone(db, &id(&company)?)
                .await?
                .map(|row| row.try_get::<String, _>("time_zone"))
                .transpose()?;
            return Ok(json!(zone));
        }
        Query::Contacts { company, after } => {
            let validated_company = id(&company)?;
            let validated_after = after.as_deref().map(id).transpose()?;
            let rows =
                wire_read_dao::contacts(db, &validated_company, validated_after.as_deref()).await?;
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
            let notes=crate::invoice_repository::projection_dao::company_directory_notes_for_organisation_id(&id(&company)?).scalar_optional::<String>(db).await?;
            return Ok(json!(notes.unwrap_or_default()));
        }
        Query::Memberships { user } => {
            let ids = crate::invoice_repository::projection_dao::company_directory_memberships_for_user_id(&id(&user)?).scalar_all::<String>(db)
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
            let rows = wire_read_dao::intake(db, &id(&user)?).await?;
            let companies = rows
                .iter()
                .map(|row| {
                    Ok((
                        row.try_get::<String, _>("id")?,
                        row.try_get::<String, _>("name")?,
                    ))
                })
                .collect::<std::result::Result<Vec<_>, sqlx::Error>>()?;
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
