use super::*;
use sqlx::postgres::PgRow;
use std::collections::HashMap;
pub(super) async fn resolve(
    db: &mut PgConnection,
    s: &Scope,
    rows: &[Notice],
    out: &mut Targets,
) -> Result<()> {
    let chats = rows
        .iter()
        .filter(|n| n.kind == "chat_message")
        .map(|n| n.id.as_str())
        .collect::<Vec<_>>();
    if !chats.is_empty() {
        for r in crate::invoice_repository::projection_dao::notice_chats_for_many_id(&chats)
            .row_all(&mut *db)
            .await?
        {
            let path = if s.dedicated || s.participant {
                let Some(run) = r.try_get::<Option<&str>, _>("run_id")? else {
                    continue;
                };
                format!("/courses/{run}/workspace#course-chat")
            } else {
                format!("/chats?room={}", r.try_get::<&str, _>("room_id")?)
            };
            let title = r
                .try_get::<Option<&str>, _>(if s.dedicated { "course" } else { "title" })?
                .unwrap_or_default();
            out.links
                .insert(r.try_get("id")?, json!({"href":path,"title":title}));
        }
    }
    let courses = rows
        .iter()
        .filter(|n| n.kind.starts_with("course_") || n.kind == "academy_course_enrolled")
        .collect::<Vec<_>>();
    if courses.is_empty() {
        return Ok(());
    }
    if !s.dedicated && !s.participant {
        let alerts = courses
            .iter()
            .filter(|n| {
                matches!(
                    n.kind.as_str(),
                    "course_start_due" | "course_start_escalated"
                )
            })
            .map(|n| n.id.as_str())
            .collect::<Vec<_>>();
        if !alerts.is_empty() {
            for row in crate::invoice_repository::projection_dao::notice_start_for_many_id(&alerts)
                .row_all(&mut *db)
                .await?
            {
                let path = format!("/readiness/{}", row.try_get::<&str, _>("run_id")?);
                out.links.insert(
                    row.try_get("id")?,
                    json!({"href":path,"title":row.try_get::<&str,_>("title")?}),
                );
            }
        }
        for (kind, view, prefix) in [
            (
                "course_start_lecturer_reminder",
                "notice_course_start_lecturer",
                "/readiness/",
            ),
            (
                "course_start_company_reminder",
                "notice_course_start_company",
                "/courses?run=",
            ),
        ] {
            let ids = courses
                .iter()
                .filter(|n| n.kind == kind)
                .filter_map(|n| n.resource.as_deref())
                .collect::<Vec<_>>();
            if !ids.is_empty() {
                let titles = super::targets_dao::course_start_runs(db, view, &ids)
                    .await?
                    .into_iter()
                    .collect::<HashMap<_, _>>();
                for n in &courses {
                    if n.kind == kind
                        && let Some(run) = n.resource.as_deref()
                        && let Some(title) = titles.get(run)
                    {
                        out.put(n, format!("{prefix}{run}"), title);
                    }
                }
            }
        }
    }
    let mut runs = BTreeSet::<String>::new();
    let mut resources = vec![];
    for n in &courses {
        let Some(k) = &n.resource else { continue };
        if source(&n.kind).is_some() {
            resources.push(k.as_str());
        } else if matches!(
            n.kind.as_str(),
            "academy_course_enrolled"
                | "course_schedule_changed"
                | "course_weighted_grade_released"
                | "course_text_exam_graded"
        ) {
            runs.insert(k.clone());
        }
    }
    let mut events = HashMap::<(String, String), PgRow>::new();
    if !resources.is_empty() {
        for r in
            crate::invoice_repository::projection_dao::notice_run_events_for_many_id(&resources)
                .row_all(&mut *db)
                .await?
        {
            runs.insert(r.try_get("run_id")?);
            events.insert((r.try_get("source")?, r.try_get("id")?), r);
        }
    }
    if runs.is_empty() {
        return Ok(());
    }
    let mut access = HashMap::<String, PgRow>::new();
    let mut releases = super::targets_dao::releases(db, runs.into_iter().collect());
    // Only the newest released review can supply a link for each course.
    while let Some(row) = std::future::poll_fn(|cx| releases.as_mut().poll_next(cx)).await {
        let r = row?;
        access.entry(r.try_get::<String, _>("id")?).or_insert(r);
    }
    for n in courses {
        let Some(id) = &n.resource else { continue };
        let event = source(&n.kind).and_then(|key| events.get(&(key.into(), id.clone())));
        let run = if let Some(row) = event {
            row.try_get("run_id")?
        } else if source(&n.kind).is_some() {
            continue;
        } else {
            id.as_str()
        };
        let Some(r) = access.get(run) else { continue };
        let learner: bool = r.try_get("learner")?;
        let staff = r.try_get::<bool, _>("teacher")? || r.try_get::<bool, _>("manager")?;
        let full = if s.dedicated {
            !r.try_get::<bool, _>("standard_only")?
        } else {
            r.try_get("premium")?
        };
        let mut title: &str = r.try_get("title")?;
        let flag = event
            .map(|e| e.try_get::<Option<bool>, _>("flag"))
            .transpose()?
            .flatten()
            .unwrap_or(false);
        let section = match n.kind.as_str() {
            "course_schedule_changed" if !s.dedicated && learner => "#course-schedule".into(),
            "academy_course_enrolled" if s.dedicated && full && learner => String::new(),
            "course_resource_shared" if s.dedicated && (full || flag) => "#course-materials".into(),
            "course_resource_shared" if full => String::new(),
            "course_assignment_published" if full && learner && r.try_get("enrolled")? => {
                title = event.ok_or(INVALID)?.try_get("title")?;
                format!("?assignment={id}#course-submissions")
            }
            "course_assignment_feedback" if full && learner => {
                let assignment: &str = event.ok_or(INVALID)?.try_get("related")?;
                format!("?assignment={assignment}#course-submissions")
            }
            "course_weighted_grade_released"
                if full && learner && r.try_get::<Option<bool>, _>("weighted")? == Some(true) =>
            {
                "#course-weighted-gradebook".into()
            }
            "course_text_exam_graded" if full && learner => {
                let Some(rev) = r.try_get::<Option<i32>, _>("revision")? else {
                    continue;
                };
                let part = if s.dedicated {
                    "course-learning"
                } else {
                    "course-exam-results"
                };
                format!("?textExamRevision={rev}#{part}")
            }
            "course_attendance_updated" if full && (!s.dedicated || learner) => String::new(),
            "course_completion_issued" | "course_completion_revoked" if full => {
                if s.dedicated {
                    if !learner || flag != (n.kind == "course_completion_issued") {
                        continue;
                    }
                    "#course-learning".into()
                } else {
                    String::new()
                }
            }
            "course_quiz_published" if !s.dedicated && full && learner => String::new(),
            "course_preparation_updated"
                if !s.dedicated && full && (staff || (flag && r.try_get("client")?)) =>
            {
                String::new()
            }
            "course_question" | "course_answer"
                if !s.dedicated
                    && full
                    && (if n.kind == "course_question" {
                        staff
                    } else {
                        flag
                    }) =>
            {
                format!("?question={id}#course-learning")
            }
            _ => continue,
        };
        out.put(n, format!("/courses/{run}/workspace{section}"), title);
    }
    Ok(())
}
fn source(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "course_completion_issued" | "course_completion_revoked" => "completion",
        "course_attendance_updated" => "attendance",
        "course_quiz_published" => "quiz",
        "course_preparation_updated" => "preparation",
        "course_question" | "course_answer" => "question",
        "course_resource_shared" => "file",
        "course_assignment_published" => "assignment",
        "course_assignment_feedback" => "feedback",
        _ => return None,
    })
}
