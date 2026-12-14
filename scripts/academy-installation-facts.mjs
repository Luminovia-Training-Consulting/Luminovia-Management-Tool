/** Private psql wire format. Only return the established operator receipt. */
import { createHash } from "node:crypto";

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

function status(row) {
  // The issuer signs millisecond boundaries. Compare the database clock with
  // the retained licence, which can be newer than the caller's signed copy.
  const [now, starts, expires, grace] = [
    row.database_time,
    row.licence_starts_at,
    row.licence_expires_at,
    row.licence_grace_until,
  ].map((value) => Date.parse(value));
  if (
    ![now, starts, expires, grace].every(Number.isFinite) ||
    starts >= expires ||
    expires > grace
  )
    invalid();
  if (now < starts) return "scheduled";
  if (now < expires) return "active";
  return now < grace ? "grace" : "expired";
}

export function preparedReceipt(row, terms) {
  // Older injected executors can already return a capability receipt.
  if (!Object.hasOwn(row, "database_time")) {
    const {
      installation_id,
      edition,
      licence_status,
      customer_ready,
      first_administrator,
    } = row;
    return {
      installation_id,
      edition,
      licence_status,
      customer_ready,
      ...(first_administrator === undefined ? {} : { first_administrator }),
    };
  }
  if (row.release_commit !== terms.release_commit) invalid();
  return {
    installation_id: row.installation_id,
    edition: row.edition,
    licence_status: status(row),
    customer_ready: false,
    lms_available: false,
    marketplace_available: false,
    company_premium_switch_available: false,
    ...(row.access_release === row.release_commit &&
    terms.modules[0] === "lms-standard"
      ? { academy_standard_only: true }
      : {}),
    ...(row.first_administrator === undefined
      ? {}
      : { first_administrator: row.first_administrator }),
  };
}

// Only sizes, anonymous active-holder markers and anonymous equality facts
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
      by_id.id is not null, by_mail.id is not null, by_mail.created_at>=q.created_at)::text
    from requests q
    left join holders by_id on by_id.id=q.user_id
    left join holders by_mail on by_mail.email=q.email;`;
}

function ledgerReceipt(lines, operational) {
  const marker = lines.next().value;
  if (marker === "absent") return null;
  if (marker !== "ledger") invalid();
  let count = 0;
  let last = null;
  let complete = true;
  const digest = createHash("sha256");
  for (;;) {
    const line = lines.next().value;
    if (line === "ledger-end") break;
    const entry = JSON.parse(line);
    if (!Array.isArray(entry) || entry.length !== (operational ? 2 : 1))
      invalid();
    const [version, hash] = entry;
    if (
      typeof version !== "string" ||
      !/^\d{14}$/.test(version) ||
      (last !== null && last >= version)
    )
      invalid();
    if (operational) {
      if (hash === null) complete = false;
      else if (typeof hash !== "string" || !/^[0-9a-f]{64}$/.test(hash))
        invalid();
      else digest.update((count ? "\n" : "") + version + ":" + hash);
    }
    count++;
    last = version;
  }
  return {
    count,
    last_version: last,
    ...(operational ? { sha256: complete ? digest.digest("hex") : null } : {}),
  };
}

function quotas(lines) {
  let seats = 0;
  let bytes = 0n;
  const requests = new Map();
  for (;;) {
    const line = lines.next().value;
    if (line === "capacity-end") break;
    if (line === "h") seats++;
    else if (/^s\d{1,19}$/.test(line)) bytes += BigInt(line.slice(1));
    else {
      const row = JSON.parse(line);
      if (!Array.isArray(row) || row.length !== 6) invalid();
      const [tag, key, bound, id, email, newEnough] = row;
      if (
        tag !== "r" ||
        typeof key !== "string" ||
        !/^[a-f0-9-]{36}$/.test(key) ||
        ![bound, id, email].every((v) => typeof v === "boolean") ||
        (newEnough !== null && typeof newEnough !== "boolean")
      )
        invalid();
      const covered = bound ? id : email && newEnough === true;
      requests.set(key, requests.get(key) === true || covered);
    }
  }
  for (const covered of requests.values()) if (!covered) seats++;
  if (bytes > BigInt(Number.MAX_SAFE_INTEGER)) invalid();
  return { occupied_seats: seats, used_storage_bytes: Number(bytes) };
}

function* records(text) {
  let start = 0;
  while (start < text.length) {
    const end = text.indexOf("\n", start);
    if (end < 0) {
      yield text.slice(start);
      return;
    }
    yield text.slice(start, end).replace(/\r$/, "");
    start = end + 1;
  }
}

export function installationInventory(output, terms, operational) {
  if (Buffer.byteLength(output) > inventoryBytes || !output.trim()) invalid();
  const lines = records(output.trim());
  const row = JSON.parse(lines.next().value);
  if (
    row.installation_id !== terms.installation_id ||
    row.edition !== terms.edition ||
    row.release_commit !== terms.release_commit
  )
    invalid();
  const target = {
    installation_id: terms.installation_id,
    edition: terms.edition,
    release_commit: terms.release_commit,
  };
  // Compatibility with operators supplying an already reduced health receipt.
  if (!Object.hasOwn(row, "database_time")) {
    if (
      !lines.next().done ||
      !["active", "grace", "expired", "scheduled"].includes(
        row.licence_status,
      ) ||
      (row.course_access_status !== null &&
        row.course_access_status !== row.licence_status)
    )
      invalid();
    const ledger = row.migration_ledger;
    if (
      ledger !== null &&
      (!Number.isSafeInteger(ledger.count) ||
        ledger.count < 0 ||
        (ledger.last_version !== null &&
          !/^\d{14}$/.test(ledger.last_version)) ||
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
  const state = status(row);
  const migration_ledger = ledgerReceipt(lines, operational);
  const quota_usage = operational ? quotas(lines) : undefined;
  if (lines.next().value !== "inventory-end" || !lines.next().done) invalid();
  return {
    ...target,
    licence_status: state,
    licence_expires_at: row.licence_expires_at,
    licence_grace_until: row.licence_grace_until,
    course_access_status:
      row.access_release === terms.release_commit ? state : null,
    migration_ledger,
    ...(operational ? { quota_usage } : {}),
  };
}
