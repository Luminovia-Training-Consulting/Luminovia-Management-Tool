//! Copy only a lesson from the current revision. Never copy a source share ID
//! into another course, even when both courses have the same organisation.
use super::*;
mod dao;
mod index;
#[cfg(test)]
mod payload_dao_test {
    use super::dao;
    use crate::invoice_repository::dao_fixture::Kind;
    use crate::invoice_repository::{ReadError, dao_fixture};

    #[tokio::test]
    #[ignore = "requires isolated PostgreSQL DAO fixture"]
    async fn payload_dao_reads_selected_revisions_in_request_order() {
        let mut tx = dao_fixture::begin().await;
        // No relation exists yet, so the empty case must avoid the database.
        assert!(dao::payloads(&mut tx, &[], &[]).await.unwrap().is_empty());
        assert!(matches!(
            dao::payloads(&mut tx, &[], &[7]).await,
            Err(ReadError::Invalid)
        ));
        dao_fixture::table(
            &mut tx,
            "materials_source_payload",
            &[
                ("id", Kind::Uuid),
                ("title", Kind::Text),
                ("version", Kind::Integer),
                ("content", Kind::Json),
            ],
        )
        .await;
        let first = "123e4567-e89b-12d3-a456-426614174000";
        let second = "123e4567-e89b-12d3-a456-426614174001";
        for (id, title, version, content) in [
            (first, "Earlier revision", "6", "[]"),
            (first, "First source", "7", "{}"),
            (second, "Second source", "9", "[]"),
        ] {
            dao_fixture::row(
                &mut tx,
                "materials_source_payload",
                &[
                    ("id", id),
                    ("title", title),
                    ("version", version),
                    ("content", content),
                ],
            )
            .await;
        }

        let rows = dao::payloads(&mut tx, &[second, first], &[9, 7])
            .await
            .unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(
            (
                rows[0].id.as_str(),
                rows[0].title.as_str(),
                rows[0].version,
                rows[0].body().unwrap()
            ),
            (second, "Second source", 9, "[]")
        );
        assert_eq!(
            (
                rows[1].id.as_str(),
                rows[1].title.as_str(),
                rows[1].version,
                rows[1].body().unwrap()
            ),
            (first, "First source", 7, "{}")
        );
        assert!(matches!(
            dao::payloads(&mut tx, &[first], &[8]).await,
            Err(ReadError::Conflict)
        ));
        let id = first;
        let content =
            serde_json::Value::String("x".repeat(super::validate::CONTENT_BYTES)).to_string();
        dao_fixture::row(
            &mut tx,
            "materials_source_payload",
            &[
                ("id", id),
                ("title", "Large source"),
                ("version", "1"),
                ("content", &content),
            ],
        )
        .await;
        let rows = dao::payloads(&mut tx, &[id], &[1]).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, id);
        assert!(matches!(rows[0].body(), Err(ReadError::TooLarge)));
    }
}
pub(in crate::invoice_repository) use dao::signatures;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Search {
    p_run_id: String,
    p_search: Option<String>,
    #[serde(default)]
    p_offset: i32,
    p_source_run_id: Option<String>,
    p_source_version: Option<i32>,
    p_lesson_id: Option<String>,
}
pub(super) async fn catalogue(db: &mut PgConnection, p: Search) -> Result<Value> {
    let a = access(db, &p.p_run_id).await?;
    if !a.staff || !a.premium {
        return Err(DENIED);
    }
    let search = p
        .p_search
        .unwrap_or_default()
        .trim_matches(' ')
        .to_lowercase();
    check(
        search.chars().count() <= 150
            && !search.contains('\0')
            && (0..=10000).contains(&p.p_offset),
    )?;
    match (p.p_source_run_id, p.p_source_version, p.p_lesson_id) {
        (None, None, None) => index::list(db, &search, p.p_offset).await,
        (Some(source), Some(version), Some(lesson))
            if version > 0 && p.p_offset == 0 && search.is_empty() =>
        {
            pick(db, &a.run, &id(&source)?, version, &id(&lesson)?).await
        }
        _ => Err(BAD),
    }
}
async fn pick(
    db: &mut PgConnection,
    run: &str,
    source: &str,
    version: i32,
    lesson_id: &str,
) -> Result<Value> {
    let mut latest = dao::versions(db, &[source]).await?;
    if latest.remove(source).ok_or(DENIED)? != Some(version) {
        return Err(CONFLICT);
    }
    let row = dao::payloads(db, &[source], &[version])
        .await?
        .pop()
        .ok_or(CONFLICT)?;
    let content = decode(row.body()?)?;
    let mut lesson = content["modules"]
        .as_array()
        .ok_or(INVALID)?
        .iter()
        .filter(|m| m["archived"] != true)
        .flat_map(|m| m["lessons"].as_array().into_iter().flatten())
        .find(|l| {
            l["archived"] != true
                && l["id"]
                    .as_str()
                    .is_some_and(|k| k.eq_ignore_ascii_case(lesson_id))
        })
        .cloned()
        .ok_or(DENIED)?;
    let refs: Vec<String> = lesson
        .get("material_ids")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();
    if refs.len() > validate::MATERIALS {
        return Err(INVALID);
    }
    let map = dao::links(db, run, source, &refs).await?;
    let mut seen = BTreeSet::new();
    let target: Vec<_> = refs
        .iter()
        .filter_map(|s| map.get(s))
        .filter(|s| seen.insert(*s))
        .collect();
    lesson.as_object_mut().ok_or(INVALID)?.remove("archived");
    lesson["material_ids"] = json!(target);
    Ok(json!({"lesson":lesson}))
}
