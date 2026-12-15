//! Fixed Rust commands invoked by other Rust handlers. Each invocation uses
//! the original session, the target authorization gate, and the same transaction.
//! Do not turn this into an RPC which accepts procedure names from a caller.
use super::{ReadError, access, pricing, training::delivery_view};
use serde_json::Value;
use sqlx::PgConnection;
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
// Only internal handlers can use this entrypoint. Like wire requests, nested
// commands must have named arguments, never positional arrays.
pub(super) trait FromCommand: Sized {
    fn from_command(route: &str, args: Value) -> Option<Self>;
}
pub(super) fn decode<T: serde::de::DeserializeOwned>(args: Value) -> Option<T> {
    if !args.is_object() {
        return None;
    }
    serde_json::from_value(args).ok()
}
pub(super) async fn call(db: &mut PgConnection, name: &'static str, args: Value) -> Result<Value> {
    let path = format!("/rpc/{name}");
    let route = format!("/rest/v1{path}");
    let (actor, parent, _): (String, String, String) = sqlx::query_as(
        "with caller as materialized (
           select auth.uid()::text as actor,current_setting('request.path') as path
         ) select actor,path,set_config('request.path',$1,true) from caller",
    )
    .bind(&path)
    .fetch_one(&mut *db)
    .await?;
    let result = async {
        access::authorize(db, &actor, &path, false).await?;
        Box::pin(dispatch(db, name, &route, args)).await
    }
    .await;
    // Restore the outer scope even after a Rust validation error. If SQL
    // aborted the transaction, preserve the original error for the caller.
    let restored = sqlx::query("select set_config('request.path',$1,true)")
        .bind(parent)
        .execute(db)
        .await;
    let value = result?;
    restored?;
    Ok(value)
}
async fn dispatch(db: &mut PgConnection, name: &str, route: &str, args: Value) -> Result<Value> {
    macro_rules! invoke {
        ($($module:ident:$paths:ident:$request:ident),* $(,)?)=>{
            $(if super::$module::$paths.contains(&route){
                let request=super::$module::$request::from_command(route,args).ok_or(BAD)?;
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
            pricing::in_plan(db, route, args).await
        }
        "training_delivery_view" | "save_training_delivery" | "save_training_venue" => {
            delivery_view::in_plan(db, name, args).await
        }
        _ => Err(BAD),
    }
}
