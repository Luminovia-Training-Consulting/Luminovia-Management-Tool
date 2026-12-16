use super::{Admin, DENIED, PgConnection, Result};
use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Order, Query};

pub(super) async fn admin(db: &mut PgConnection) -> Result<Admin> {
    let (sql, args) = statement(
        Query::select()
            .column("role")
            .from(("private", "academy_brand_mutate_roles"))
            .order_by("role", Order::Asc)
            .lock_shared(),
    );
    sqlx::query_with(sql, args).execute(&mut *db).await?;
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .expr_as(text("installation_id"), "installation_id")
            .column("edition")
            .from(("private", "academy_brand_admin")),
    );
    let (id, installation, edition) = sqlx::query_as_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(Admin {
        id,
        installation,
        edition,
    })
}

pub(super) async fn audit(
    db: &mut PgConnection,
    actor: &str,
    action: &str,
    installation: Option<&str>,
    details: String,
    fields: Option<Vec<&str>>,
) -> Result<()> {
    sqlx::query(crate::admin_activity::ACADEMY_BRAND_MUTATE_AUDIT)
        .bind(actor)
        .bind(action)
        .bind(installation)
        .bind(details)
        .bind(fields)
        .execute(db)
        .await?;
    Ok(())
}

pub(super) async fn brand(db: &mut PgConnection) -> Result<(i32, [Option<String>; 3])> {
    let (sql, args) = statement(
        Query::select()
            .columns(["version", "name", "short_name", "theme_color"])
            .from(("private", "academy_brand_mutate_name"))
            .lock_exclusive(),
    );
    let (version, name, short, color) = sqlx::query_as_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok((version, [name, short, color]))
}

pub(super) async fn links(db: &mut PgConnection) -> Result<(i32, [Option<String>; 4])> {
    let (sql, args) = statement(
        Query::select()
            .columns([
                "version",
                "support_url",
                "privacy_url",
                "legal_url",
                "terms_url",
            ])
            .from(("private", "academy_brand_mutate_links"))
            .lock_exclusive(),
    );
    let (version, support, privacy, legal, terms) = sqlx::query_as_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok((version, [support, privacy, legal, terms]))
}

pub(super) async fn save_brand(
    db: &mut PgConnection,
    version: i32,
    values: [Option<&str>; 3],
) -> Result<()> {
    let [name, short, color] = values.map(|value| value.map(str::to_owned));
    let (sql, args) = statement(
        Query::update()
            .table(("private", "academy_brand_mutate_name"))
            .value("version", version)
            .value("name", name)
            .value("short_name", short)
            .value("theme_color", color),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn save_links(
    db: &mut PgConnection,
    version: i32,
    values: [Option<&str>; 4],
) -> Result<()> {
    let [support, privacy, legal, terms] = values.map(|value| value.map(str::to_owned));
    let (sql, args) = statement(
        Query::update()
            .table(("private", "academy_brand_mutate_links"))
            .value("version", version)
            .value("support_url", support)
            .value("privacy_url", privacy)
            .value("legal_url", legal)
            .value("terms_url", terms),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn clear(
    db: &mut PgConnection,
    icon: bool,
    next: i32,
    expected: i32,
) -> Result<Option<i32>> {
    let (view, columns): (_, &[_]) = if icon {
        (
            "academy_brand_mutate_icon",
            &["icon_192", "icon_512", "maskable_512", "scanners"],
        )
    } else {
        ("academy_brand_mutate_logo", &["png", "scanner"])
    };
    let mut query = Query::update();
    query.table(("private", view)).value("version", next);
    for &column in columns {
        query.value(column, Expr::null());
    }
    let (sql, args) = statement(
        query
            .and_where(Expr::col("version").eq(expected))
            .returning_col("version"),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}
