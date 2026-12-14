//! Internal discussions and teaching preparation operations.
use super::{InvoiceRepository, InvoiceSession, ReadError, arguments};
use crate::identifiers::parse_uuid_bytes;
use sqlx::PgConnection;

mod discussion;
mod teaching;

type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const INVALID: ReadError = ReadError::Invalid;
const CONFLICT: ReadError = ReadError::Conflict;

super::api_routes::api_routes! {
    COMMENTS_ROUTES,CommentsRequest,comments;
    CommentContext(discussion::Resource),"comment_context",false,discussion::context;
    ResourceComments(discussion::Page),"resource_comments",false,discussion::list;
    AddComment(discussion::Add),"add_resource_comment",true,discussion::add;
    EditComment(discussion::Edit),"edit_resource_comment",true,discussion::edit;
    ModerateComment(discussion::Moderate),"moderate_resource_comment",true,discussion::moderate;
    Outline(teaching::Outline),"course_teaching_outline_access",false,teaching::outline;
    PrepareExam(teaching::Exam),"mark_course_exam_prepared",true,teaching::prepare_exam;
}

fn uuid(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}

async fn context(db: &mut PgConnection, name: &'static str, value: &str) -> Result<()> {
    sqlx::query("select set_config($1,$2,true)")
        .bind(name)
        .bind(value)
        .execute(db)
        .await?;
    Ok(())
}
