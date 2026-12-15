//! Topic matching for the Academy support link picker. A transaction receives
//! only the caller's active selections and the public taxonomy, never hidden
//! course identifiers. Access by company, block and claim stays per row.
use super::*;
use crate::invoice_repository::subject::Areas;
use std::collections::{BTreeMap, BTreeSet};

pub(super) async fn scope(db: &mut PgConnection) -> Result<()> {
    let facts = bounded(
        sqlx::query_as::<_, (String, Option<String>, bool)>(
            "select id::text,parent_id::text,selected from private.assist_topic_facts limit 50001",
        )
        .fetch_all(&mut *db)
        .await?,
    )?;
    if facts.is_empty() {
        return Ok(());
    }
    let mut tree = BTreeMap::new();
    let mut selected = Vec::new();
    for (id, parent, active) in facts {
        if active {
            selected.push(id.clone());
        }
        tree.insert(id, parent);
    }
    let index = Areas::new(&tree);
    let areas = selected
        .iter()
        .map(|id| index.get(id))
        .collect::<BTreeSet<_>>();
    // Keep archived requirements in the tree, including their historical
    // parents. Only active lecturer topics can qualify as a selection.
    let matching = if areas.is_empty() {
        Vec::new()
    } else {
        tree.keys()
            .filter(|id| areas.contains(&index.get(id)))
            .map(String::as_str)
            .collect()
    };
    sqlx::query("select set_config('luminovia.support_topics',$1,true)")
        .bind(format!("{{{}}}", matching.join(",")))
        .execute(db)
        .await?;
    Ok(())
}
