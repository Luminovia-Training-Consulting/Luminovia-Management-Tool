//! Historical Compose snapshots only. No database connection, credentials,
//! or mutable statements. The native operator uses parameterized SQLx reads.
use super::super::{Terms, verify};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::Read;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    terms: Terms,
    exact: bool,
    operational: bool,
}

const FIELDS: &str = "
      'installation_id', identity.installation_id,
      'edition', identity.edition,
      'release_commit', licence.terms->>'release_commit',
      'database_time', statement_timestamp(),
      'licence_starts_at', licence.starts_at,
      'licence_expires_at', licence.expires_at,
      'licence_grace_until', licence.grace_until,
      'access_release', access.release_commit";
const TABLES: &str = "
    from private.installation_identity identity
    join private.installation_verified_licence licence using (installation_id)
    left join private.academy_course_access access using (installation_id)";

// Only anonymous markers cross the process boundary. Matching multiple
// account rows must not count one reservation more than once.
fn capacity(id: &str) -> String {
    format!(
        "
    select 's' || size_bytes::text from public.document_versions;
    with holders as materialized (
      select u.id, lower(u.email) email, u.created_at
      from auth.users u join public.profiles p on p.id=u.id and p.active
      where exists(select from public.user_roles r where r.user_id=u.id)
    ), requests as materialized (
      select gen_random_uuid() token,user_id,email,created_at
      from private.academy_account_requests
      where installation_id='{id}'::uuid and status in ('reserved','cleanup')
    )
    select 'h' from holders
    union all
    select json_build_array('r',q.token,q.user_id is not null,
      by_id.id is not null, by_mail.id is not null, by_mail.created_at, q.created_at)::text
    from requests q
    left join holders by_id on by_id.id=q.user_id
    left join holders by_mail on by_mail.email=q.email;
    select 'capacity-end';"
    )
}

pub(crate) fn build() -> Option<Value> {
    let mut input = Vec::new();
    std::io::stdin().take(16385).read_to_end(&mut input).ok()?;
    if input.len() > 16384 {
        return None;
    }
    let Request {
        terms,
        exact,
        operational,
    } = serde_json::from_slice(&input).ok()?;
    // The operator only interpolates a canonical UUID, a closed edition enum,
    // a lowercase commit hash and canonical terms with a fixed schema.
    verify::validate_terms(&terms).ok()?;
    let id = &terms.installation_id;
    let edition = &terms.edition;
    let release = &terms.release_commit;
    let exact_filter = if exact {
        let wire = serde_json::to_string(&terms).ok()?;
        if wire.contains(['\'', '\\', '\n', '\r']) {
            return None;
        }
        format!("and licence.terms = '{wire}'::jsonb")
    } else {
        String::new()
    };
    // Keep source statements inside the historical database. Version-only
    // ledgers remain readable by ordinary status.
    let (digest, quota) = if operational {
        (
            ", encode(sha256(convert_to(statements[1], 'UTF8')), 'hex')",
            capacity(id),
        )
    } else {
        ("", String::new())
    };
    let sql = format!(
        r"
    begin read only;
    set transaction isolation level repeatable read;
    select jsonb_build_object({FIELDS})
    {TABLES}
    where identity.singleton and identity.installation_id = '{id}'::uuid
      and identity.edition = '{edition}'
      and licence.terms->>'release_commit' = '{release}'
      {exact_filter};
    \if :ROW_COUNT
    select to_regclass('supabase_migrations.schema_migrations') is not null
      as academy_has_ledger \gset
    \if :academy_has_ledger
    select 'ledger';
    select json_build_array(version{digest}) from supabase_migrations.schema_migrations order by version;
    select 'ledger-end';
    \else
    select 'absent';
    \endif
    {quota}
    select 'inventory-end';
    \endif
    commit;
  "
    );
    Some(json!({"sql":sql,"licenceFields":FIELDS,"licenceTables":TABLES}))
}
