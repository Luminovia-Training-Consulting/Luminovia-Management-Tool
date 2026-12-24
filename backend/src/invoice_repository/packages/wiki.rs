use super::*;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ManageWikiCourseTemplateInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Reference {
    p_page_id: String,
    p_revision: i32,
    p_template_id: String,
    p_remove: bool,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_organisation_id: Option<String>,
}
pub(super) async fn reference(db: &mut PgConnection, p: Reference) -> Result<Value> {
    let page = id(&p.p_page_id)?;
    let template = id(&p.p_template_id)?;
    let org = p.p_organisation_id.as_deref().map(id).transpose()?;
    local_context!(&mut *db,
        "wiki_target" => &page,
        "wiki_template" => &template,
    )
    .await?;
    if let Some(company) = &org {
        crate::invoice_repository::row_dao::package_wiki_profile()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        crate::invoice_repository::row_dao::package_wiki_roles()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        crate::invoice_repository::row_dao::package_wiki_members(company)
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        crate::invoice_repository::row_dao::package_wiki_companies(company)
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    let (current, published): (i32, Option<i32>) =
        crate::invoice_repository::projection_dao::package_wiki_pages()
            .record_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    if current != p.p_revision || Some(current) == published {
        return Err(CONFLICT);
    }
    dao::check(db, dao::Gate::Wiki { remove: p.p_remove }).await?;
    let r = crate::invoice_repository::projection_dao::package_wiki_scope()
        .row_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let owner = r.try_get::<Option<&str>, _>(0)?;
    let allowed = if let Some(company) = org.as_deref() {
        owner == Some(company)
    } else {
        let courses = r.try_get::<bool, _>(1)?;
        let client = r.try_get::<bool, _>(2)?;
        let global = owner.is_none() && (r.try_get::<bool, _>(3)? || !r.try_get::<bool, _>(4)?);
        let readable = r.try_get::<bool, _>(5)?
            || r.try_get::<bool, _>(6)?
            || r.try_get::<bool, _>(7)?
            || (!client && r.try_get::<bool, _>(8)?);
        courses || readable && (!client || global)
    };
    if !allowed {
        return Err(DENIED);
    }
    if p.p_remove {
        crate::invoice_repository::mutation_dao::delete_package_wiki_links(
            db, page, current, template,
        )
        .await?;
    } else {
        use crate::invoice_repository::wiki::needs_link;
        // Keep the idempotent target in the bounded snapshot without asking
        // PostgreSQL to compute a priority boolean sort. Rust decides whether
        // it was already linked and applies the cap to the remaining rows.
        let links = dao::links(db, &template, current).await?;
        if needs_link(&links, &template)? {
            crate::invoice_repository::insert_dao::package_wiki_links(db, page, current, template)
                .await?;
        }
    }
    Ok(Value::Null)
}
