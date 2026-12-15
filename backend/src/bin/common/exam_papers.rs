//! Shared, scope-bound facts. Include withdrawn and unclean revisions so
//! the Rust selector never silently resurrects an older paper. No object
//! paths, names, digest values or content leave the storage projection.
macro_rules! paper_rows {
    ($scope:literal) => {
        paper_rows!($scope, "")
    };
    ($scope:literal, $identity:literal) => {
        concat!(
            "select r.id run_id,",
            $identity,
            "v.document_id,v.version::bigint revision,
        x.removed_at is not null removed,d.deleted_at is not null deleted,
        v.status::text scan_status,v.sha256 is not null hashed,v.mime_type::text media_type
        from ",
            $scope,
            " r join private.course_exam_documents x on x.run_id=r.id
        join public.document_versions v on v.id=x.version_id
        join public.documents d on d.id=v.document_id
        where x.audience='students'"
        )
    };
}

pub(crate) const ALERT_SETTINGS: &str =
    "select r.id as run_id,e.required,e.without_exam_version,e.version,
 exists(select from private.course_text_exam_versions t where t.run_id=r.id) as written,
 exists(select from private.course_timed_exams t where t.run_id=r.id) as timed
 from portal_alerts.target r left join private.course_exam_settings e on e.run_id=r.id";
pub(crate) const ALERT_PAPERS: &str = paper_rows!("portal_alerts.target");
