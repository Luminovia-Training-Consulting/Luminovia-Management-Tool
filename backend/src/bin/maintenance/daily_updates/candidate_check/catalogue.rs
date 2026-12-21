//! Restore canonical public curriculum rows in the owned disposable candidate database.

use super::process::run_sql;
use luminovia_backend::hex::sha256_hex;
use sea_query::{Alias, Expr, ExprTrait, OnConflict, PostgresQueryBuilder, Query, SimpleExpr};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

#[derive(Deserialize)]
struct CatalogueIdentities {
    blocks: Vec<IdentityBlock>,
    source_ids: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct IdentityBlock {
    code: String,
    id: String,
    template_id: String,
}

#[derive(Deserialize)]
struct CourseCatalogue {
    schema_version: u64,
    provider: String,
    source_count: usize,
    blocks: Vec<CatalogueBlock>,
}

#[derive(Deserialize)]
struct CatalogueBlock {
    id: String,
    provider: String,
    code: String,
    title: String,
    description: String,
    syllabus: String,
    prerequisites: String,
    duration_days: i64,
    duration_hours: i64,
    theory_percent: Option<i64>,
    practice_percent: Option<i64>,
    notes: String,
    default_template_id: String,
    sources: Vec<CatalogueSource>,
}

#[derive(Deserialize)]
struct CatalogueSource {
    id: String,
    file_name: String,
    sha256: String,
    page_count: i64,
    content_pages: Vec<i64>,
    created_on: String,
    revision_on: String,
    is_primary: bool,
}

fn stable_catalogue_id(identities: &CatalogueIdentities, key: &str) -> String {
    if let Some(code) = key.strip_prefix("block:")
        && let Some(b) = identities.blocks.iter().find(|b| b.code == code)
    {
        return b.id.clone();
    }
    if let Some(code) = key.strip_prefix("template:")
        && let Some(b) = identities.blocks.iter().find(|b| b.code == code)
    {
        return b.template_id.clone();
    }
    if key.starts_with("source:")
        && let Some(id) = identities.source_ids.get(&sha256_hex(key.as_bytes()))
    {
        return id.clone();
    }
    let hex = sha256_hex(format!("luminovia-course-catalogue:{key}").as_bytes());
    format!(
        "{}-{}-4{}-a{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[13..16],
        &hex[17..20],
        &hex[20..32]
    )
}

fn check_text(val: &str) -> Result<(), String> {
    if val.contains('\0') {
        return Err("Invalid catalogue text value.".to_owned());
    }
    Ok(())
}

fn uuid_expr(value: &str) -> SimpleExpr {
    Expr::val(value).cast_as(Alias::new("uuid"))
}

fn int_array_expr(pages: &[i64]) -> SimpleExpr {
    let vals: Vec<i32> = pages
        .iter()
        .filter_map(|&p| i32::try_from(p).ok())
        .collect();
    Expr::val(vals)
}

pub(crate) fn render_catalogue_restore_sql(data_dir: &Path) -> Result<String, String> {
    let cat_raw = fs::read_to_string(data_dir.join("course-building-blocks.json"))
        .map_err(|e| format!("Failed to read course-building-blocks.json: {e}"))?;
    let id_raw = fs::read_to_string(data_dir.join("course-catalogue-identities.json"))
        .map_err(|e| format!("Failed to read course-catalogue-identities.json: {e}"))?;
    let catalogue: CourseCatalogue = serde_json::from_str(&cat_raw)
        .map_err(|e| format!("Invalid course catalogue JSON: {e}"))?;
    let identities: CatalogueIdentities = serde_json::from_str(&id_raw)
        .map_err(|e| format!("Invalid catalogue identities JSON: {e}"))?;

    if catalogue.schema_version != 1
        || catalogue.provider != "course-catalogue"
        || catalogue.blocks.is_empty()
    {
        return Err("Invalid course catalogue.".to_owned());
    }

    let mut seen_ids = BTreeSet::new();
    let mut check_id = |value: &str, key: &str| -> Result<(), String> {
        check_text(value)?;
        if !seen_ids.insert(value.to_owned()) || value != stable_catalogue_id(&identities, key) {
            return Err("Unrecognised or repeated catalogue identity.".to_owned());
        }
        Ok(())
    };

    let mut block_ins = Query::insert();
    block_ins
        .into_table(("public", "building_blocks"))
        .columns([
            "id",
            "provider",
            "code",
            "title",
            "description",
            "syllabus",
            "prerequisites",
            "duration_days",
            "duration_hours",
            "theory_percent",
            "practice_percent",
            "notes",
        ])
        .on_conflict(OnConflict::column("id").do_nothing().to_owned());

    let mut source_ins = Query::insert();
    source_ins
        .into_table(("public", "building_block_sources"))
        .columns([
            "id",
            "building_block_id",
            "file_name",
            "sha256",
            "page_count",
            "content_pages",
            "created_on",
            "revision_on",
            "is_primary",
        ])
        .on_conflict(OnConflict::column("id").do_nothing().to_owned());

    let mut tpl_ins = Query::insert();
    tpl_ins
        .into_table(("public", "course_templates"))
        .columns([
            "id",
            "title",
            "description",
            "syllabus",
            "prerequisites",
            "building_block_id",
            "building_block_source_id",
        ])
        .on_conflict(OnConflict::column("id").do_nothing().to_owned());

    let mut link_updates = Vec::with_capacity(catalogue.blocks.len());
    let mut total_sources = 0usize;

    for b in &catalogue.blocks {
        check_id(&b.id, &format!("block:{}", b.code))?;
        check_id(&b.default_template_id, &format!("template:{}", b.code))?;
        if b.provider != catalogue.provider {
            return Err("Each block requires the catalogue namespace.".to_owned());
        }
        for s in [
            &b.provider,
            &b.code,
            &b.title,
            &b.description,
            &b.syllabus,
            &b.prerequisites,
            &b.notes,
        ] {
            check_text(s)?;
        }
        let primaries: Vec<&CatalogueSource> = b.sources.iter().filter(|s| s.is_primary).collect();
        if primaries.len() != 1 {
            return Err("Each block requires exactly one primary source.".to_owned());
        }
        block_ins
            .values([
                uuid_expr(&b.id),
                Expr::val(&b.provider),
                Expr::val(&b.code),
                Expr::val(&b.title),
                Expr::val(&b.description),
                Expr::val(&b.syllabus),
                Expr::val(&b.prerequisites),
                Expr::val(b.duration_days),
                Expr::val(b.duration_hours),
                Expr::val(b.theory_percent),
                Expr::val(b.practice_percent),
                Expr::val(&b.notes),
            ])
            .map_err(|e| format!("Failed to build building_blocks insert: {e}"))?;

        for s in &b.sources {
            check_id(&s.id, &format!("source:{}:{}", s.file_name, s.sha256))?;
            if s.content_pages.is_empty()
                || s.content_pages
                    .iter()
                    .any(|&p| p <= 0 || p > s.page_count || i32::try_from(p).is_err())
            {
                return Err("Invalid catalogue source pages.".to_owned());
            }
            for txt in [&s.file_name, &s.sha256, &s.created_on, &s.revision_on] {
                check_text(txt)?;
            }
            source_ins
                .values([
                    uuid_expr(&s.id),
                    uuid_expr(&b.id),
                    Expr::val(&s.file_name),
                    Expr::val(&s.sha256),
                    Expr::val(s.page_count),
                    int_array_expr(&s.content_pages),
                    Expr::val(&s.created_on).cast_as(Alias::new("date")),
                    Expr::val(&s.revision_on).cast_as(Alias::new("date")),
                    Expr::val(s.is_primary),
                ])
                .map_err(|e| format!("Failed to build building_block_sources insert: {e}"))?;
            total_sources += 1;
        }

        let tpl_title = format!("{} · {}", b.code, b.title);
        tpl_ins
            .values([
                uuid_expr(&b.default_template_id),
                Expr::val(&tpl_title),
                Expr::val(&b.description),
                Expr::val(&b.syllabus),
                Expr::val(&b.prerequisites),
                uuid_expr(&b.id),
                uuid_expr(&primaries[0].id),
            ])
            .map_err(|e| format!("Failed to build course_templates insert: {e}"))?;

        let mut upd = Query::update();
        upd.table(("public", "building_blocks"))
            .value("default_template_id", uuid_expr(&b.default_template_id))
            .and_where(Expr::col("id").eq(uuid_expr(&b.id)))
            .and_where(Expr::col("default_template_id").is_null());
        link_updates.push(upd.to_string(PostgresQueryBuilder));
    }

    if catalogue.source_count != total_sources {
        return Err("Catalogue source count mismatch.".to_owned());
    }

    let mut stmts = vec![
        "begin;".to_owned(),
        "set local search_path=pg_catalog;".to_owned(),
        format!("{};", block_ins.to_string(PostgresQueryBuilder)),
        format!("{};", source_ins.to_string(PostgresQueryBuilder)),
        format!("{};", tpl_ins.to_string(PostgresQueryBuilder)),
    ];
    for upd in link_updates {
        stmts.push(format!("{upd};"));
    }
    stmts.push("commit;".to_owned());
    Ok(stmts.join("\n"))
}

pub(super) async fn restore_catalogue_if_present(
    scratch: &Path,
    candidate_root: &Path,
    project: &str,
    environment: &BTreeMap<String, String>,
    secrets: &[String],
) -> Result<(), String> {
    let data_dir = if scratch
        .join("backend/data/course-building-blocks.json")
        .is_file()
    {
        scratch.join("backend/data")
    } else if candidate_root
        .join("backend/data/course-building-blocks.json")
        .is_file()
    {
        candidate_root.join("backend/data")
    } else if scratch.join("data/course-building-blocks.json").is_file() {
        scratch.join("data")
    } else if candidate_root
        .join("data/course-building-blocks.json")
        .is_file()
    {
        candidate_root.join("data")
    } else {
        return Ok(());
    };
    let sql = render_catalogue_restore_sql(&data_dir)?;
    run_sql(project, scratch, environment, secrets, &sql, 30_000, false).await?;
    Ok(())
}
