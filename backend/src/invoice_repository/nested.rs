//! Fixed Rust commands invoked by other Rust handlers. Each invocation uses
//! the original session, the target authorization gate, and the same transaction.
//! Do not turn this into an RPC which accepts procedure names from a caller.
use super::{ReadError, access, pricing, training::delivery_view};
use serde_json::Value;
use sqlx::PgConnection;
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
pub(super) async fn call(db: &mut PgConnection, name: &'static str, args: Value) -> Result<Value> {
    let path = format!("/rpc/{name}");
    let route = format!("/rest/v1{path}");
    let bytes = serde_json::to_vec(&args).map_err(|_| BAD)?;
    let (actor, parent): (String, String) =
        sqlx::query_as("select auth.uid()::text,current_setting('request.path')")
            .fetch_one(&mut *db)
            .await?;
    sqlx::query("select set_config('request.path',$1,true)")
        .bind(&path)
        .execute(&mut *db)
        .await?;
    access::authorize(db, &actor, &path, false).await?;
    let result = Box::pin(dispatch(db, name, &route, &bytes)).await?;
    sqlx::query("select set_config('request.path',$1,true)")
        .bind(parent)
        .execute(db)
        .await?;
    Ok(result)
}
async fn dispatch(db: &mut PgConnection, name: &str, route: &str, bytes: &[u8]) -> Result<Value> {
    macro_rules! invoke {
        ($($module:ident:$paths:ident:$request:ident),* $(,)?)=>{
            $(if super::$module::$paths.contains(&route){
                let request=super::$module::$request::parse(route,bytes).ok_or(BAD)?;
                return Box::pin(request.invoke(db)).await
            })*
        }
    }
    invoke! {
    discussions:DISCUSSIONS_ROUTES:DiscussionsRequest,
    files_admin:FILES_ADMIN_ROUTES:FilesAdminRequest,
    workspace:WORKSPACE_ROUTES:WorkspaceRequest,
    exams:EXAMS_ROUTES:ExamsRequest,
    materials:MATERIALS_ROUTES:MaterialsRequest,
    readiness:READINESS_ROUTES:ReadinessRequest,
    attendance:ATTENDANCE_ROUTES:AttendanceRequest,
    pathways:PATHWAYS_ROUTES:PathwaysRequest,
    assistance:ASSISTANCE_ROUTES:AssistanceRequest,
    messaging:MESSAGING_ROUTES:MessagingRequest,
    jobs:JOB_ROUTES:JobRequest,
    preferences:PERSONAL_ROUTES:PersonalRequest,
    catalogue:CATALOGUE_ROUTES:CatalogueRequest,
        }
    match name {
        "commission_access" | "configure_compensation_policy" => {
            pricing::in_plan(db, route, bytes).await
        }
        "training_delivery_view" | "save_training_delivery" | "save_training_venue" => {
            delivery_view::in_plan(db, name, bytes).await
        }
        _ => Err(BAD),
    }
}
