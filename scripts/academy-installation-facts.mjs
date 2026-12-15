/** Private psql wire format. Only return the established operator receipt. */
import { spawnSync } from "node:child_process";
import { offlineAcademyOperator } from "./academy-licence.mjs";

export const inventoryBytes = 16 * 1024 * 1024;
const invalid = () => {
  throw new Error("academy_status_target_mismatch");
};

export const licenceFields = `
      'installation_id', identity.installation_id,
      'edition', identity.edition,
      'release_commit', licence.terms->>'release_commit',
      'database_time', statement_timestamp(),
      'licence_starts_at', licence.starts_at,
      'licence_expires_at', licence.expires_at,
      'licence_grace_until', licence.grace_until,
      'access_release', access.release_commit`;
export const licenceTables = `
    from private.installation_identity identity
    join private.installation_verified_licence licence using (installation_id)
    left join private.academy_course_access access using (installation_id)`;

// Only sizes, anonymous holder markers, match facts and timestamps
// cross the process boundary. Tokens are local to one statement. Multiple
// matching identities must never count the same reservation twice.
export function capacityFacts(installation) {
  return `
    select 's' || size_bytes::text from public.document_versions;
    with holders as materialized (
      select u.id, lower(u.email) email, u.created_at
      from auth.users u join public.profiles p on p.id=u.id and p.active
      where exists(select from public.user_roles r where r.user_id=u.id)
    ), requests as materialized (
      select gen_random_uuid() token,user_id,email,created_at
      from private.academy_account_requests
      where installation_id=${installation}::uuid and status in ('reserved','cleanup')
    )
    select 'h' from holders
    union all
    select json_build_array('r',q.token,q.user_id is not null,
      by_id.id is not null, by_mail.id is not null, by_mail.created_at, q.created_at)::text
    from requests q
    left join holders by_id on by_id.id=q.user_id
    left join holders by_mail on by_mail.email=q.email;`;
}

export function installationInventory(output, terms, operational) {
  if (Buffer.byteLength(output) > inventoryBytes || !output.trim()) invalid();
  const text = output.trim();
  const end = text.indexOf("\n");
  const row = JSON.parse(end < 0 ? text : text.slice(0, end));
  const target = {
    installation_id: terms.installation_id,
    edition: terms.edition,
    release_commit: terms.release_commit,
  };
  if (!Object.hasOwn(row, "database_time")) {
    if (end >= 0) invalid();
    return cleanReceipt(row, target, operational);
  }
  // Raw snapshots have a separate, bounded line protocol. Only the Rust
  // operator reduces timestamps, reservation facts and ledger fingerprints.
  const result = spawnSync(offlineAcademyOperator(), ["--read-inventory"], {
    env: {},
    encoding: "utf8",
    timeout: 15000,
    maxBuffer: 16384,
    input: JSON.stringify({ ...target, operational }) + "\n" + text,
  });
  if (result.error || result.status !== 0) invalid();
  const receipt = JSON.parse(result.stdout);
  const clean = cleanReceipt(receipt, target, operational);
  return {
    ...clean,
    licence_expires_at: receipt.licence_expires_at,
    licence_grace_until: receipt.licence_grace_until,
  };
}

function cleanReceipt(row, target, operational) {
  if (
    row.installation_id !== target.installation_id ||
    row.edition !== target.edition ||
    row.release_commit !== target.release_commit
  )
    invalid();
  if (
    !["active", "grace", "expired", "scheduled"].includes(row.licence_status) ||
    (row.course_access_status !== null &&
      row.course_access_status !== row.licence_status)
  )
    invalid();
  const ledger = row.migration_ledger;
  if (
    ledger !== null &&
    (!Number.isSafeInteger(ledger.count) ||
      ledger.count < 0 ||
      (ledger.last_version !== null && !/^\d{14}$/.test(ledger.last_version)) ||
      (operational &&
        ledger.sha256 !== null &&
        !/^[a-f0-9]{64}$/.test(ledger.sha256)))
  )
    invalid();
  if (
    operational &&
    ![
      row.quota_usage?.occupied_seats,
      row.quota_usage?.used_storage_bytes,
    ].every((n) => Number.isSafeInteger(n) && n >= 0)
  )
    invalid();
  return {
    ...target,
    licence_status: row.licence_status,
    course_access_status: row.course_access_status,
    migration_ledger:
      ledger === null
        ? null
        : {
            count: ledger.count,
            last_version: ledger.last_version,
            ...(operational ? { sha256: ledger.sha256 } : {}),
          },
    ...(operational
      ? {
          quota_usage: {
            occupied_seats: row.quota_usage.occupied_seats,
            used_storage_bytes: row.quota_usage.used_storage_bytes,
          },
        }
      : {}),
  };
}
