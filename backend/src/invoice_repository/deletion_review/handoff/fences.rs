//! Inspect only the names of relations in another operation's scope. Its
//! stored predicates and any IDs embedded in them must stay in PostgreSQL.
use super::*;

#[derive(Deserialize)]
enum Relation {
    #[serde(rename = "public.organisation_contacts")]
    Contacts,
    #[serde(rename = "private.course_workspace_settings")]
    Workspaces,
    #[serde(rename = "private.company_dispatch_settings")]
    Dispatch,
    #[serde(
        rename = "public.profiles",
        alias = "public.organisations",
        alias = "public.course_runs"
    )]
    Related,
    #[serde(other)]
    Other,
}

struct Handoff<'a> {
    source: &'a str,
    replacement: Option<&'a str>,
    org: &'a str,
    runs: &'a BTreeSet<String>,
    defaults: bool,
}

impl Handoff<'_> {
    fn conflicts(&self, kind: &str, id: &str, names: &str) -> Result<bool> {
        let direct = match kind {
            "organisation_contact" => id == self.source || Some(id) == self.replacement,
            "organisation" => id == self.org,
            "course_run" => self.runs.contains(id),
            _ => false,
        };
        // A direct target is fenced even with an empty scope.
        if direct {
            return Ok(true);
        }
        if names.len() > BYTES {
            return Err(ReadError::TooLarge);
        }
        let names: Vec<Relation> = serde_json::from_str(names).map_err(|_| INVALID)?;
        Ok(checked(names)?.into_iter().any(|relation| match relation {
            Relation::Contacts => kind != "organisation_contact",
            Relation::Workspaces => kind != "course_run" && !self.runs.is_empty(),
            Relation::Dispatch => self.defaults,
            Relation::Related => !matches!(kind, "course_run" | "organisation"),
            Relation::Other => false,
        }))
    }
}

pub(super) async fn check(
    db: &mut PgConnection,
    source: &str,
    replacement: Option<&str>,
    org: &str,
    runs: &BTreeSet<String>,
    defaults: bool,
) -> Result<()> {
    // The caller holds the deletion and both assignment locks. Use exactly
    // the run IDs from its snapshot. Never truncate the set of operations.
    let handoff = Handoff {
        source,
        replacement,
        org,
        runs,
        defaults,
    };
    let mut rows = sqlx::query_as::<_, (String, String, String)>(
        "select o.kind,o.target_id::text,jsonb_path_query_array(o.scope,'strict $[*].table')::text
         from private.deletion_operations o
         where o.status<>'completed' or
           (o.kind='organisation_contact' and o.target_id in ($1::text::uuid,$2::text::uuid))",
    )
    .bind(source)
    .bind(replacement)
    .fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let (kind, id, names) = row?;
        if handoff.conflicts(&kind, &id, &names)? {
            return Err(CHANGED);
        }
    }
    Ok(())
}
