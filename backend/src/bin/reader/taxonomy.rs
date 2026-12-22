//! Scoped exceptions for the offline command installer. Every trigger still
//! runs outside its own exact writer statement, including nested writes.
#[path = "taxonomy_dao.rs"]
mod dao;
use super::business_activity::sql;
use luminovia_backend::invoice_repository::activity_fingerprint;
use luminovia_backend::invoice_repository::taxonomy_prior as prior;
use std::io::{self, Write};

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    dao::write_views(out, login)?;
    let actor = dao::actor_when(login);
    for hook in HOOKS {
        hook.install(out, login, &actor)?;
    }
    Ok(())
}

struct Hook {
    table: &'static str,
    event: &'static str,
    name: &'static str,
    function: &'static str,
    digest: &'static str,
    original: &'static str,
    guard: &'static str,
    previous: &'static [&'static str],
}

impl Hook {
    fn install(&self, out: &mut impl Write, login: &str, actor: &str) -> io::Result<()> {
        let Self {
            table,
            event,
            name,
            function,
            digest,
            original,
            guard,
            previous,
        } = self;
        // Preserve the installed order. Only the current DAO statements need hashing.
        let current =
            previous
                .iter()
                .filter_map(|s| luminovia_backend::invoice_repository::CourseWrite::replacement(s))
                .chain(previous.iter().filter_map(|s| {
                    luminovia_backend::invoice_repository::JobCommand::replacement(s)
                }))
                .chain(
                    (*table == "private.learning_program_courses")
                        .then(luminovia_backend::invoice_repository::path_step_signature),
                )
                .chain(previous.iter().filter_map(|s| {
                    luminovia_backend::invoice_repository::ImportTopics::replacement(s)
                }))
                .chain(previous.iter().filter_map(|s| match *s {
                    prior::PLAN_JOB => Some(
                        luminovia_backend::invoice_repository::RecordedWrite::Topics.signature(),
                    ),
                    sql::REVIEWED_UPDATED_PLAN_CAT_RUNS => Some(
                        luminovia_backend::invoice_repository::RecordedWrite::Publish.signature(),
                    ),
                    sql::REVIEWED_CREATED_IMPORT_RUNS => {
                        Some(luminovia_backend::invoice_repository::IntakeWrite::Run.signature())
                    }
                    sql::REVIEWED_CREATED_BLOCK_LOAD_RUNS => Some(
                        luminovia_backend::invoice_repository::IntakeWrite::BlockRun.signature(),
                    ),
                    sql::REVIEWED_UPDATED_IMPORT_RUNS => Some(
                        luminovia_backend::invoice_repository::IntakeWrite::Publish.signature(),
                    ),
                    _ => None,
                }))
                .chain(
                    luminovia_backend::invoice_repository::taxonomy_writes(table)
                        .iter()
                        .copied(),
                )
                .chain((*table == "public.course_runs").then(|| {
                    luminovia_backend::invoice_repository::AcademyWrite::Publish.signature()
                }))
                .map(|s| format!("'{}'", activity_fingerprint(s)));
        let allowed = previous
            .iter()
            .map(|pin| format!("'{pin}'"))
            .chain(current)
            .chain(
                (*table == "private.learning_program_courses")
                    .then(|| format!("'{}'", super::business_activity::PREVIOUS_STEP_INSERT)),
            )
            .collect::<Vec<_>>()
            .join(",");
        dao::write_hook_ddl(
            out,
            dao::HookDdl {
                login,
                actor,
                table,
                event,
                name,
                function,
                digest,
                original,
                guard,
                allowed: &allowed,
            },
        )
    }
}

const SELECTED: &str = "new.topic_id::text=any(string_to_array(current_setting('luminovia.selected_topics',true),','))";

const HOOKS: &[Hook] = &[
    Hook {
        table: "public.topics",
        event: "BEFORE INSERT OR UPDATE OF parent_id, archived_at",
        name: "topics_valid_hierarchy",
        function: "validate_taxonomy_hierarchy",
        digest: "e47e2817b69b5bbdb7356737e80b07187e141dbb8a0f4773be3aded89778ac38",
        original: "",
        guard: "current_setting('request.path',true) in ('/rpc/save_taxonomy_topic','/rpc/set_taxonomy_topic_archived')",
        previous: &[
            sql::CREATED_KNOWLEDGE_WRITE_TOPICS,
            sql::REVIEWED_UPDATED_KNOWLEDGE_WRITE_TOPICS,
            sql::REVIEWED_UPDATED_KNOWLEDGE_WRITE_TOPICS_2,
        ],
    },
    Hook {
        table: "public.lecturer_topics",
        event: "BEFORE INSERT OR UPDATE OF topic_id",
        name: "lecturer_topic_active",
        function: "require_active_topic_reference",
        digest: "ec73507825915a9207dffe41618a7976f44b7583c7830a35a1491840bd40ce84",
        original: "",
        guard: SELECTED,
        previous: &[prior::LECTURER, prior::OWN_EXPERTISE],
    },
    Hook {
        table: "public.course_template_topics",
        event: "BEFORE INSERT OR UPDATE OF topic_id",
        name: "template_topic_active",
        function: "require_active_topic_reference",
        digest: "ec73507825915a9207dffe41618a7976f44b7583c7830a35a1491840bd40ce84",
        original: "",
        guard: SELECTED,
        previous: &[
            prior::EDIT_TEMPLATE,
            prior::IMPORT_TEMPLATE,
            prior::CREATE_TEMPLATE,
            prior::CREATOR_COPY,
            prior::SERIES_COPY,
        ],
    },
    Hook {
        table: "public.job_requirements",
        event: "BEFORE INSERT OR UPDATE OF topic_id",
        name: "job_topic_active",
        function: "require_active_topic_reference",
        digest: "ec73507825915a9207dffe41618a7976f44b7583c7830a35a1491840bd40ce84",
        original: "",
        guard: SELECTED,
        previous: &[
            prior::IMPORT_JOB,
            prior::PLAN_JOB,
            prior::CREATE_JOB,
            prior::EDIT_JOB,
            prior::COPY_JOB,
            prior::REPLACEMENT,
        ],
    },
    Hook {
        table: "public.course_runs",
        event: "BEFORE INSERT OR UPDATE OF template_id, organisation_id",
        name: "course_run_template_owner",
        function: "validate_course_template_owner",
        digest: "aa0bec26d90e5f73cde98f4eee9225534c1d579ec9877d73978137228d34a42f",
        original: "",
        guard: "new.template_id is not null",
        previous: &[
            sql::REVIEWED_CREATED_IMPORT_RUNS,
            sql::REVIEWED_UPDATED_CATALOGUE_COURSE_MOVE,
            sql::REVIEWED_UPDATED_EDIT_RUN,
            sql::REVIEWED_CREATED_EDIT_RUN,
            sql::REVIEWED_CREATED_BLOCK_LOAD_RUNS,
            sql::REVIEWED_UPDATED_LIFECYCLE_RUNS,
            sql::REVIEWED_UPDATED_LIFECYCLE_RUNS_2,
            sql::REVIEWED_CREATED_DUPLICATE_TARGET,
            sql::REVIEWED_CREATED_CALENDAR_NEW_RUN,
            sql::REVIEWED_CREATED_CALENDAR_NEW_RUN_2,
            sql::REVIEWED_CREATED_CREATE_JOB_RUNS,
        ],
    },
    Hook {
        table: "public.course_runs",
        event: "BEFORE UPDATE OF published, archived_at",
        name: "course_run_publication_template_owner",
        function: "validate_course_template_owner",
        digest: "aa0bec26d90e5f73cde98f4eee9225534c1d579ec9877d73978137228d34a42f",
        original: "((new.published AND (new.archived_at IS NULL) AND ((NOT old.published) OR (old.archived_at IS NOT NULL))))",
        guard: "new.template_id is not null",
        previous: &[
            prior::ARCHIVE,
            sql::REVIEWED_UPDATED_IMPORT_RUNS,
            sql::REVIEWED_UPDATED_EDIT_RUN_2,
            sql::REVIEWED_UPDATED_PLAN_CAT_RUNS,
            sql::REVIEWED_UPDATED_ACADEMY_PUBLISH_RUN,
            sql::REVIEWED_UPDATED_CATALOGUE_COURSE_RUNS,
        ],
    },
    Hook {
        table: "public.course_templates",
        event: "BEFORE UPDATE OF owner_organisation_id",
        name: "course_template_scope",
        function: "validate_course_template_scope",
        digest: "7c74f0c5fb9bc69efc93dad81710d1c3a56569a6bb734e3759bd437167926cfb",
        original: "",
        guard: "new.id=old.id and new.building_block_id is not distinct from old.building_block_id and new.building_block_source_id is not distinct from old.building_block_source_id",
        previous: &[sql::REVIEWED_UPDATED_EDIT_TEMPLATE],
    },
    Hook {
        table: "private.learning_program_courses",
        event: "BEFORE INSERT",
        name: "bind_learning_program_course_identity",
        function: "bind_learning_program_course_identity",
        digest: "98d143012c8a0c2d62c040e0501b13eed274ffce3c01b1bff19ed178eade06b5",
        original: "",
        guard: "current_setting('request.path',true)='/rpc/save_learning_program' and new.curriculum_course_id is not distinct from new.course_id",
        previous: &[],
    },
];

pub(crate) fn trigger_pins() -> impl Iterator<Item = (String, String, String, String)> {
    HOOKS.iter().map(|h| {
        (
            h.table.to_owned(),
            h.name.to_owned(),
            h.function.to_owned(),
            h.digest.to_owned(),
        )
    })
}

#[cfg(test)]
#[test]
fn previous_topic_writes_keep_their_scope_and_order() {
    use sha2::{Digest, Sha256};
    // Computed from ff39f5a before retiring the legacy topic commands.
    let mut snapshot = Sha256::new();
    for hook in HOOKS {
        for pin in hook.previous {
            snapshot.update(format!("{}|{}|{pin}\n", hook.table, hook.name));
        }
    }
    assert_eq!(
        luminovia_backend::hex::encode_lower(&snapshot.finalize()),
        "2bdaaa49ffd62084ac57b9e9883df87cd5af4805463e7189507821f1083908cd"
    );
}
