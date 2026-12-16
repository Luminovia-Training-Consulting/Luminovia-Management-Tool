//! Course fingerprints are part of existing review digests. Only the exact
//! shapes produced here can be converted to a typed relation.
use super::super::{Result, uuid};
use crate::invoice_repository::builder;
use sea_query::{Expr, ExprTrait, Query};

#[derive(Clone, Copy)]
pub(in crate::invoice_repository::deletion_review) enum Link {
    Material,
    Revision,
    Evaluation,
    Session,
}

impl Link {
    fn parts(self) -> (&'static str, &'static str) {
        match self {
            Self::Material => ("run_id='", "'::uuid and x.category='material'"),
            Self::Revision => (
                "resource_id in (select id from private.course_resources where run_id='",
                "'::uuid and category='material')",
            ),
            Self::Evaluation => (
                "evaluation_id in (select id from private.course_evaluations where run_id='",
                "'::uuid)",
            ),
            Self::Session => (
                "course_session_id in (select id from public.course_sessions where course_run_id='",
                "'::uuid)",
            ),
        }
    }

    pub(in crate::invoice_repository::deletion_review) fn fingerprint(self, id: &str) -> String {
        let (prefix, suffix) = self.parts();
        format!("x.{prefix}{id}{suffix}")
    }

    fn condition(self, alias: &'static str, id: Expr) -> Expr {
        let material = Expr::Constant("material".into());
        let (key, table, column) = match self {
            Self::Material => {
                return Expr::col((alias, "run_id"))
                    .eq(id)
                    .and(Expr::col((alias, "category")).eq(material));
            }
            Self::Revision => ("resource_id", ("private", "course_resources"), "run_id"),
            Self::Evaluation => ("evaluation_id", ("private", "course_evaluations"), "run_id"),
            Self::Session => (
                "course_session_id",
                ("public", "course_sessions"),
                "course_run_id",
            ),
        };
        let mut rows = Query::select()
            .column("id")
            .from(table)
            .and_where(Expr::col(column).eq(id))
            .take();
        if matches!(self, Self::Revision) {
            rows.and_where(Expr::col("category").eq(material));
        }
        Expr::col((alias, key)).in_subquery(rows)
    }
}

pub(super) fn lower(input: &str) -> Result<Option<Expr>> {
    let mut body = input;
    while let Some(inner) = body.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
        body = inner;
    }
    let (alias, body) = if let Some(rest) = body.strip_prefix("x.") {
        ("x", rest)
    } else if let Some(rest) = body.strip_prefix("y.") {
        ("y", rest)
    } else {
        return Ok(None);
    };
    for link in [
        Link::Material,
        Link::Revision,
        Link::Evaluation,
        Link::Session,
    ] {
        let (prefix, suffix) = link.parts();
        let Some(rest) = body.strip_prefix(prefix) else {
            continue;
        };
        let suffix = if matches!(link, Link::Material) && alias == "y" {
            "'::uuid and y.category='material'"
        } else {
            suffix
        };
        let Some(value) = rest.strip_suffix(suffix) else {
            continue;
        };
        if value.len() != 36 || value.contains('\'') {
            continue;
        }
        return Ok(Some(link.condition(alias, builder::uuid(&uuid(value)?))));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_course_links_bind_only_the_selected_run() {
        let id = "00000000-0000-4000-8000-000000000033";
        for link in [
            Link::Material,
            Link::Revision,
            Link::Evaluation,
            Link::Session,
        ] {
            let rule = link.fingerprint(id);
            for input in [rule.clone(), format!("(({rule}))").replace("x.", "y.")] {
                let (sql, args) =
                    builder::statement(Query::select().expr(lower(&input).unwrap().unwrap()));
                assert_eq!(args.0.0.len(), 1);
                assert!(!sql.0.contains(id));
                assert!(sql.0.contains(if input.starts_with("x.") {
                    r#""x"."#
                } else {
                    r#""y"."#
                }));
            }
            for invalid in [
                format!("({rule}"),
                format!("{rule} and x.active"),
                format!("{rule} or {rule}"),
                rule.replace("x.", "z."),
            ] {
                assert!(lower(&invalid).unwrap().is_none());
            }
        }
        let session = format!(
            "x.course_session_id in (select id from public.course_sessions where course_run_id='{id}'::uuid)"
        );
        assert_eq!(Link::Session.fingerprint(id), session);
        assert!(
            lower(&session.replace("public.", "private."))
                .unwrap()
                .is_none()
        );
        assert!(
            lower(&Link::Material.fingerprint(id).replace("material", "report"))
                .unwrap()
                .is_none()
        );
    }
}
