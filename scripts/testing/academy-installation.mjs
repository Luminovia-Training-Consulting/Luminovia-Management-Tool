/** Disposable historical schema fixtures only. Production installation
 * commands use the signed operator over a private Unix socket. */
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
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
import {
  academyBrandColor,
  academyBrandName,
  academyBrandShortName,
} from "../../src/features/branding/academy-branding-schema.ts";


let cachedOpsBin;
function opsBinary() {
  if (process.env.PORTAL_OPS_BIN) return process.env.PORTAL_OPS_BIN;
  if (cachedOpsBin) return cachedOpsBin;
  const backend = fileURLToPath(new URL("../../backend/", import.meta.url));
  const build = spawnSync(
    "cargo",
    [
      "build",
      "--locked",
      "--offline",
      "--message-format=json",
      "--features",
      "finance-db",
      "--bin",
      "luminovia-ops",
    ],
    {
      cwd: backend,
      encoding: "utf8",
      maxBuffer: 16 * 1024 * 1024,
      stdio: ["ignore", "pipe", "pipe"],
    },
  );
  if (build.error || build.status !== 0)
    throw new Error("academy_native_operator_required");
  const artifact = build.stdout
    .trim()
    .split("\n")
    .filter(Boolean)
    .map((line) => JSON.parse(line))
    .find(
      (row) =>
        row.reason === "compiler-artifact" &&
        row.target?.name === "luminovia-ops" &&
        row.executable,
    );
  if (!artifact?.executable) throw new Error("academy_native_operator_required");
  cachedOpsBin = artifact.executable;
  return cachedOpsBin;
}

function pemString(key, type) {
  if (typeof key === "string" || Buffer.isBuffer(key)) return key.toString();
  return key.export({ type, format: "pem" }).toString();
}

export function buildOfflineRustTool(kind, name) {
  const res = spawnSync(
    opsBinary(),
    ["--academy-rust-tool", kind, name],
    { encoding: "utf8", maxBuffer: 1024 * 1024 },
  );
  if (res.error || res.status !== 0)
    throw new Error("academy_native_operator_required");
  return res.stdout.trim();
}

export function signAcademyLicence(terms, privateKey) {
  const res = spawnSync(opsBinary(), ["--academy-licence", "sign-stdin"], {
    input: JSON.stringify({
      terms,
      private_key_pem: pemString(privateKey, "pkcs8"),
    }),
    encoding: "utf8",
    maxBuffer: 65536,
  });
  if (res.error || res.status !== 0)
    throw new Error(res.stderr?.trim() || "academy_licence_terms");
  return res.stdout.trim();
}

export function verifyAcademyLicence(envelope, publicKey, expected, now = Date.now()) {
  const res = spawnSync(opsBinary(), ["--academy-licence", "verify-stdin"], {
    input: JSON.stringify({
      envelope,
      public_key_pem: pemString(publicKey, "spki"),
      expected,
      observed_ms: now,
    }),
    encoding: "utf8",
    maxBuffer: 65536,
  });
  if (res.error || res.status !== 0)
    throw new Error(res.stderr?.trim() || "academy_licence_rejected");
  return JSON.parse(res.stdout);
}

export function verifyAcademyLicenceRenewal({ previousEnvelope, envelope, publicKey, expected, now = Date.now() }) {
  const res = spawnSync(opsBinary(), ["--academy-licence", "verify-stdin"], {
    input: JSON.stringify({
      previous_envelope: previousEnvelope,
      envelope,
      public_key_pem: pemString(publicKey, "spki"),
      expected,
      observed_ms: now,
    }),
    encoding: "utf8",
    maxBuffer: 65536,
  });
  if (res.error || res.status !== 0)
    throw new Error(res.stderr?.trim() || "academy_licence_rejected");
  return JSON.parse(res.stdout);
}
const sqlText = (value) => "'" + String(value).replaceAll("'", "''") + "'";
const authIdPattern = /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;

function requireFixtureTransport(executeSql) {
  if (
    process.env.PORTAL_RUST_STORAGE_ONLY === "1" ||
    typeof executeSql !== "function"
  )
    throw new Error("academy_native_operator_required");
}

const inventoryBytes = 16 * 1024 * 1024;
const invalid = () => {
  throw new Error("academy_status_target_mismatch");
};

let fixture;
function inventoryCommand(mode, input) {
  fixture ??= buildOfflineRustTool("--example", "academy_inventory_fixture");
  const result = spawnSync(fixture, [mode], {
    env: {},
    encoding: "utf8",
    timeout: 15000,
    maxBuffer: 16384,
    input,
  });
  if (result.error || result.status !== 0) invalid();
  return JSON.parse(result.stdout);
}

// Only the historical read-only transport uses a generated statement.
// Live installations send signed commands directly over the private socket.
function inventoryPlan(terms, exact = false, operational = false) {
  const plan = inventoryCommand(
    "--inventory-plan",
    JSON.stringify({ terms, exact, operational }),
  );
  if (typeof plan?.sql !== "string" || !plan.sql.trim()) invalid();
  return plan;
}

function installationInventory(output, terms, operational) {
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
  const receipt = inventoryCommand(
    "--read-inventory",
    JSON.stringify({ ...target, operational }) + "\n" + text,
  );
  const clean = cleanReceipt(receipt, target, operational);
  return {
    ...clean,
    licence_expires_at: receipt.licence_expires_at,
    licence_grace_until: receipt.licence_grace_until,
  };
}

export async function readAcademyInstallationStatus(
  {
    envelope,
    publicKey,
    expected,
    now,
    requireExactLicence = false,
    operationalInventory = false,
  },
  executeSql,
) {
  const { terms } = verifyAcademyLicence(envelope, publicKey, expected, now);
  requireFixtureTransport(executeSql);
  const plan = inventoryPlan(terms, requireExactLicence, operationalInventory);
  const output = await executeSql(plan.sql);
  return installationInventory(output, terms, operationalInventory);
}

function validatedBrand(brand) {
  if (!brand) return undefined;
  const name = academyBrandName.parse(brand.name);
  const shortName = academyBrandShortName.parse(brand.short_name);
  const color = academyBrandColor.parse(brand.theme_color);
  return { name, short_name: shortName, theme_color: color };
}

function pinPdfBrand(terms, brand) {
  if (!brand) return "";
  const {
    name,
    short_name: shortName,
    theme_color: color,
  } = validatedBrand(brand);
  return `select private.pin_academy_pdf_release_brand(
    ${sqlText(terms.installation_id)}::uuid, ${sqlText(terms.release_commit)},
    ${sqlText(name)}, ${sqlText(shortName)}, ${sqlText(color)});`;
}

/** Forward only verified terms and confirm that the database accepted the same installation. */
export async function prepareAcademyInstallation(
  {
    envelope,
    publicKey,
    expected,
    now,
    firstAdministrator,
    firstProfile,
    releasePdfBrand,
  },
  executeSql,
) {
  const { state, terms } = verifyAcademyLicence(
    envelope,
    publicKey,
    expected,
    now,
  );
  if (state !== "active") throw new Error("academy_licence_is_not_active");
  if (
    firstAdministrator !== undefined &&
    (typeof firstAdministrator !== "string" ||
      !authIdPattern.test(firstAdministrator))
  )
    throw new Error("academy_first_administrator_id_invalid");
  requireFixtureTransport(executeSql);
  const adminId = firstAdministrator?.toLowerCase();
  if (firstProfile !== undefined)
    throw new Error("academy_profile_requires_native_handover");
  let current;
  {
    const { licenceQuery } = inventoryPlan(terms);
    const receipt = adminId
      ? ` || jsonb_build_object('first_administrator', private.bootstrap_academy_first_administrator(
        ${sqlText(terms.installation_id)}::uuid, ${sqlText(terms.release_commit)}, ${sqlText(adminId)}::uuid))`
      : "";
    const result = await executeSql(`
    begin;
    select private.provision_customer_installation(${sqlText(terms.installation_id)}::uuid,${sqlText(terms.edition)});
    select private.apply_verified_installation_licence(${sqlText(JSON.stringify(terms))}::jsonb);
    ${pinPdfBrand(terms, releasePdfBrand)}
    select verified.data${receipt}
    from (${licenceQuery}) as verified(data);
    commit;
  `);
    const row = JSON.parse(result.trim());
    if (Object.hasOwn(row, "database_time")) {
      const inventory = installationInventory(
        result.trim() + "\nabsent\ninventory-end",
        terms,
        false,
      );
      current = {
        installation_id: row.installation_id,
        edition: row.edition,
        licence_status: inventory.licence_status,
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
    } else {
      const {
        installation_id,
        edition,
        licence_status,
        customer_ready,
        first_administrator,
      } = row;
      current = {
        installation_id,
        edition,
        licence_status,
        customer_ready,
        ...(first_administrator === undefined ? {} : { first_administrator }),
      };
    }
  }
  if (
    current.installation_id !== terms.installation_id ||
    current.edition !== terms.edition ||
    current.licence_status !== "active" ||
    typeof current.customer_ready !== "boolean" ||
    (adminId !== undefined && current.first_administrator !== adminId)
  )
    throw new Error("academy_installation_confirmation_failed");
  return current;
}

/** Update only the pinned licence. A precise successor is safe to resume on retry. */
export async function renewAcademyInstallationLicence(input, executeSql) {
  const { previous, state, terms } = verifyAcademyLicenceRenewal(input);
  requireFixtureTransport(executeSql);
  const installation = sqlText(terms.installation_id);
  const edition = sqlText(terms.edition);
  const newTerms = sqlText(JSON.stringify(terms));
  if (state !== "active") {
    const result = await executeSql(`
      begin read only;
      select exists (
        select 1
        from private.installation_identity identity
        join private.installation_verified_licence licence using (installation_id)
        where identity.installation_id = ${installation}::uuid
          and identity.edition = ${edition}
          and licence.terms = ${newTerms}::jsonb
      );
      commit;
    `);
    if (result.trim() !== "t")
      throw new Error("academy_install_renewal_inactive");
    return;
  }
  const previousTerms = sqlText(JSON.stringify(previous));
  const result = await executeSql(`
    begin;
    do $renewal$
    declare current_terms jsonb;
    begin
      perform 1 from private.installation_identity
      where installation_id = ${installation}::uuid and edition = ${edition}
      for update;
      if not found then
        raise exception 'Academy licence renewal target differs' using errcode = '22023';
      end if;
      select terms into current_terms from private.installation_verified_licence
      where installation_id = ${installation}::uuid;
      if current_terms = ${newTerms}::jsonb then
        return;
      end if;
      if current_terms is distinct from ${previousTerms}::jsonb then
        raise exception 'Academy licence changed concurrently' using errcode = '40001';
      end if;
      if clock_timestamp() < ${sqlText(terms.starts_at)}::timestamptz
        or clock_timestamp() >= ${sqlText(terms.expires_at)}::timestamptz then
        raise exception 'Academy licence renewal is inactive' using errcode = '22023';
      end if;
      perform private.apply_verified_installation_licence(${newTerms}::jsonb);
    end
    $renewal$;
    select coalesce(terms = ${newTerms}::jsonb, false)
    from private.installation_verified_licence
    where installation_id = ${installation}::uuid;
    commit;
  `);
  if (result.trim() !== "t")
    throw new Error("academy_install_renewal_database_receipt");
}

/** Open or close only the course profile for a prepared, exact licensed release.
 * An expired signed licence remains sufficient to close its own profile.
 */
export async function configureAcademyCourseAccess(
  { envelope, publicKey, expected, now, enabled, releasePdfBrand },
  executeSql,
) {
  const { state, terms } = verifyAcademyLicence(
    envelope,
    publicKey,
    expected,
    now,
  );
  requireFixtureTransport(executeSql);
  if (typeof enabled !== "boolean")
    throw new Error("academy_course_access_option_invalid");
  if (enabled && state !== "active")
    throw new Error("academy_licence_is_not_active");
  let current;
  {
    const installation = sqlText(terms.installation_id);
    const release = sqlText(terms.release_commit);
    const result = await executeSql(`
    begin;
    ${enabled ? pinPdfBrand(terms, releasePdfBrand) : ""}
    select private.configure_academy_course_access(${installation}::uuid, ${release}, ${enabled})
    from private.installation_identity
    where installation_id = ${installation}::uuid and edition = ${sqlText(terms.edition)};
    select jsonb_build_object(
      'installation_id', identity.installation_id,
      'edition', identity.edition,
      'access_release', access.release_commit
    )
    from private.installation_identity identity
    left join private.academy_course_access access using (installation_id)
    where identity.singleton;
    commit;
  `);
    const stored = JSON.parse(result.trim());
    current = {
      installation_id: stored.installation_id,
      edition: stored.edition,
      release_commit: terms.release_commit,
      enabled: stored.access_release === terms.release_commit,
    };
  }
  if (
    current.installation_id !== terms.installation_id ||
    current.edition !== terms.edition ||
    current.release_commit !== terms.release_commit ||
    current.enabled !== enabled
  )
    throw new Error("academy_course_access_confirmation_failed");
  return current;
}
