//! Side effects computed by the same transaction that changes the LMS row.
use super::ReadError;
use serde_json::json;
use sqlx::PgConnection;
type Result<T> = std::result::Result<T, ReadError>;

pub(super) fn attendance_register_status<'a>(
    previous_state: &str,
    previous_register: Option<&str>,
    state: &str,
    register: Option<&'a str>,
) -> Option<&'a str> {
    if previous_state != state && previous_register == register {
        match state {
            "attended" => Some("present"),
            "absent" => Some("absent"),
            _ => None,
        }
    } else {
        register
    }
}

pub(super) async fn completion_pdf_brand(db: &mut PgConnection) -> Result<Option<String>> {
    let source=sqlx::query_as::<_,(Option<String>,Option<String>,Option<String>,Option<String>,Option<String>,Option<String>)>(
        "select override_name,override_short_name,override_theme_color,release_name,release_short_name,release_theme_color
         from private.learning_completion_brand_facts"
    ).fetch_optional(db).await?;
    Ok(source.map(|(name, short_name, theme_color, release_name, release_short_name, release_theme_color)|{
        json!({
            "name":name.or(release_name).unwrap_or_else(||"Academy".to_owned()),
            "short_name":short_name.or(release_short_name).unwrap_or_else(||"Academy".to_owned()),
            "theme_color":theme_color.or(release_theme_color).unwrap_or_else(||"#172b4b".to_owned()),
        }).to_string()
    }))
}

pub(super) async fn readiness_task_notice(db: &mut PgConnection, key: &str) -> Result<()> {
    sqlx::query("select set_config('luminovia.readiness_notice_task',$1,true)")
        .bind(key)
        .execute(&mut *db)
        .await?;
    sqlx::query("insert into private.learning_readiness_notice(user_id,kind,resource_id)
      select user_id,'readiness_task',id from private.learning_readiness_recipient
      on conflict(user_id,kind,resource_id) do update set read_at=null,created_at=$1::text::timestamptz")
         .bind(jiff::Timestamp::now().to_string()).execute(db).await?;
    Ok(())
}
