//! Course, assignment and version ownership with fixed table/column pairs.
//! The run must exist in the caller's view even when its UUID is known.
use super::{Result, frozen, group, key_filter};
use sea_query::{Expr, ExprTrait, JoinType, Query};

const ASSIGNMENT: &str = "x.assignment_id in (select assignment.id from private.course_assignments assignment\n      join public.course_runs scoped on scoped.id = assignment.run_id where ";
const ATTEMPTS: &str =
    "in (select attempt.id from private.course_assignment_attempts attempt where ";
const FEEDBACK: &str = "x.kind = 'course_assignment_feedback' and x.resource_id ";

pub(in crate::invoice_repository::deletion_review) fn assignment(course: &str) -> String {
    format!("{ASSIGNMENT}{})", course.replace("x.", "scoped."))
}

pub(in crate::invoice_repository::deletion_review) fn dependents(
    attempts: &str,
) -> (String, String) {
    let source = format!("{ATTEMPTS}{})", attempts.replace("x.", "attempt."));
    (
        format!("x.attempt_id {source}"),
        format!("{FEEDBACK}{source}"),
    )
}

pub(in crate::invoice_repository::deletion_review) fn run_settings(run: &str) -> String {
    format!("x.run_id in (select x.id from public.course_runs x where {run})")
}

fn parent(input: &str, scoped: bool) -> Result<Option<Expr>> {
    if input.contains("y.") || (scoped && input.contains("x.")) {
        return Ok(None);
    }
    let normalized;
    let rule = if scoped {
        normalized = input.replace("scoped.", "x.");
        normalized.as_str()
    } else {
        input
    };
    if let Some(keys) = key_filter::lower(rule)? {
        return Ok(Some(keys));
    }
    if !rule
        .trim_start_matches('(')
        .starts_with("x.id = any(array[")
    {
        return Ok(None);
    }
    frozen::lower(rule)
}

// The inner relation always has a fresh alias. It must not inherit the
// outer row's id or treat a document version as a course identifier.
fn projection(part: &str) -> Result<Option<Expr>> {
    let Some((column, query)) = part.split_once(" in (select ") else {
        return Ok(None);
    };
    let (key, table, prefix, scoped) = match column {
        "x.run_id" if query.starts_with("x.id ") => (
            "run_id",
            "course_runs",
            "x.id from public.course_runs x where ",
            false,
        ),
        "x.course_run_id" => (
            "course_run_id",
            "course_runs",
            "x.id from public.course_runs x where ",
            false,
        ),
        "x.job_id" if query.starts_with("x.id ") => {
            ("job_id", "jobs", "x.id from public.jobs x where ", false)
        }
        "x.run_id" => (
            "run_id",
            "course_runs",
            "scoped.id from public.course_runs scoped where ",
            true,
        ),
        "x.job_id" => (
            "job_id",
            "jobs",
            "scoped.id from public.jobs scoped where ",
            true,
        ),
        "x.file_version_id" => (
            "file_version_id",
            "document_versions",
            "scoped.id from public.document_versions scoped where ",
            true,
        ),
        "x.submitted_version_id" => (
            "submitted_version_id",
            "document_versions",
            "scoped.id from public.document_versions scoped where ",
            true,
        ),
        "x.version_id" => (
            "version_id",
            "document_versions",
            "scoped.id from public.document_versions scoped where ",
            true,
        ),
        _ => return Ok(None),
    };
    let Some(body) = query.strip_prefix(prefix).and_then(|s| s.strip_suffix(')')) else {
        return Ok(None);
    };
    let Some(filter) = parent(body, scoped)? else {
        return Ok(None);
    };
    let ids = Query::select()
        .column(("x", "id"))
        .from_as(("public", table), "x")
        .and_where(filter)
        .take();
    Ok(Some(Expr::col(("x", key)).in_subquery(ids)))
}

fn attempt_arm(part: &str) -> Result<Option<Expr>> {
    if part.starts_with("x.file_version_id ") {
        return projection(part);
    }
    let Some(body) = part
        .strip_prefix(ASSIGNMENT)
        .and_then(|s| s.strip_suffix(')'))
    else {
        return Ok(None);
    };
    let Some(filter) = parent(body, true)? else {
        return Ok(None);
    };
    let assigned = Query::select()
        .column(("assignment", "id"))
        .from_as(("private", "course_assignments"), "assignment")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_runs"),
            "x",
            Expr::col(("x", "id")).equals(("assignment", "run_id")),
        )
        .and_where(filter)
        .take();
    Ok(Some(
        Expr::col(("x", "assignment_id")).in_subquery(assigned),
    ))
}

pub(super) fn feedback_or_review(part: &str) -> Result<Option<Expr>> {
    let (key, query) = if let Some(source) = part.strip_prefix(FEEDBACK) {
        ("resource_id", source)
    } else if let Some(source) = part.strip_prefix("x.attempt_id ") {
        ("attempt_id", source)
    } else {
        return Ok(None);
    };
    let Some(rule) = query
        .strip_prefix(ATTEMPTS)
        .and_then(|s| s.strip_suffix(')'))
    else {
        return Ok(None);
    };
    if rule.contains("x.") {
        return Ok(None);
    }
    let Some(filter) = group(&rule.replace("attempt.", "x."), attempt_arm)? else {
        return Ok(None);
    };
    let attempts = Query::select()
        .column(("x", "id"))
        .from_as(("private", "course_assignment_attempts"), "x")
        .and_where(filter)
        .take();
    let belongs = Expr::col(("x", key)).in_subquery(attempts);
    Ok(Some(if key == "resource_id" {
        Expr::col(("x", "kind"))
            .eq(Expr::Constant("course_assignment_feedback".into()))
            .and(belongs)
    } else {
        belongs
    }))
}

fn arm(part: &str) -> Result<Option<Expr>> {
    if part.starts_with(ASSIGNMENT) {
        return attempt_arm(part);
    }
    if part.starts_with("x.attempt_id ") || part.starts_with(FEEDBACK) {
        return feedback_or_review(part);
    }
    if part.starts_with("x.job_id=") {
        return key_filter::lower(part);
    }
    projection(part)
}

pub(super) fn lower(input: &str) -> Result<Option<Expr>> {
    if !input.contains(" in (select ") {
        return Ok(None);
    }
    group(input, arm)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projections_require_the_whole_parent_and_correct_alias() {
        let id = "00000000-0000-4000-8000-000000000033";
        let run = format!("(x.id='{id}'::uuid)");
        let settings = run_settings(&run);
        let link = assignment(&run);
        let (review, feedback) = dependents(&link);
        assert_eq!(
            settings,
            format!(
                "x.run_id in (select x.id from public.course_runs x where (x.id='{id}'::uuid))"
            )
        );
        assert_eq!(
            link,
            format!(
                "x.assignment_id in (select assignment.id from private.course_assignments assignment\n      join public.course_runs scoped on scoped.id = assignment.run_id where (scoped.id='{id}'::uuid))"
            )
        );
        let source = format!(
            "in (select attempt.id from private.course_assignment_attempts attempt where {})",
            link.replace("x.assignment_id", "attempt.assignment_id")
        );
        assert_eq!(review, format!("x.attempt_id {source}"));
        assert_eq!(
            feedback,
            format!("x.kind = 'course_assignment_feedback' and x.resource_id {source}")
        );
        for rule in [settings, link, review, feedback] {
            assert!(lower(&rule).unwrap().is_some(), "{rule}");
            for invalid in [
                format!("{rule} and x.active"),
                format!("{rule} or x.active"),
                rule.replace("public.course_runs", "private.course_runs"),
                rule.replace("id='", "id!='"),
            ] {
                assert!(lower(&invalid).unwrap().is_none(), "{invalid}");
            }
        }
    }
}
