//! No mutation, scope predicates or deletion plans are granted to the reader.
//! reader_deletion_* are private intermediates for the three scoped outputs.
use super::{Projection, commands::Commands};
#[path = "deletion_index/courses.rs"]
mod courses;
#[path = "deletion_index/operations.rs"]
mod operations;
#[path = "deletion_index/resources.rs"]
mod resources;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "deletion_index_actor",
        r#"select a.id,current_setting('request.path',true) route,
 nullif(current_setting('luminovia.deletion_kind',true),'') kind,
 exists(select from public.user_roles u join public.role_permissions p on p.role=u.role
 where u.user_id=a.id and u.role in ('owner','admin') and p.permission='users.manage') manager,
 exists(select from private.reader_grants where permission='users.roles.manage') roles,
 exists(select from private.reader_grants where permission='contracts.manage') contracts,
 exists(select from private.reader_grants where permission='contracts.read') read_contracts,
 exists(select from private.reader_grants where permission='finance.manage') finance,
 exists(select from private.reader_grants where permission='jobs.manage') jobs,
 exists(select from private.reader_grants where permission='organisations.manage') companies,
 exists(select from private.reader_grants where permission='courses.manage') courses,
 exists(select from private.reader_grants where permission='chat.moderate') moderate,
 exists(select from private.reader_roles where role='client') client,
 case when exists(select from private.reader_roles where role='admin') then 3
 when exists(select from private.reader_roles where role='management') then 2
 when exists(select from private.reader_roles where role in ('lecturer','senior_lecturer','client','guest','participant')) then 1
 else 0 end authority_rank
 from private.reader_identity a join private.reader_installation i on i.edition='internal'
 where a.operational and a.id=auth.uid() and current_setting('request.path',true) in
 ('/rpc/deletion_access','/rpc/deletion_resources','/rpc/deletion_operations','/rpc/deletion_status')"#,
    ),
    Projection::new("reader_deletion_courses", courses::ROWS),
    Projection::new("deletion_index_resources", resources::ROWS),
    Projection::new("deletion_index_operations", operations::ROWS),
];
pub(super) fn commands(_c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    Ok(())
}
