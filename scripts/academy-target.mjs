import { academyPlan } from "./native-maintenance.mjs";

// Never pass a complete environment, release receipt or customer input to a planner.
const pick = (value, keys) =>
  Object.fromEntries(keys.map((key) => [key, value?.[key]]));
const targetKeys = [
  "installation_id",
  "edition",
  "portal_origin",
  "api_base_url",
  "compose_project",
  "backend_network",
  "data_directory",
  "backup_directory",
];
const shared = [
  "ACADEMY_INSTALLATION_ID",
  "ACADEMY_EDITION",
  "COMPOSE_PROJECT_NAME",
  "PORTAL_BACKEND_NETWORK",
  "PORTAL_DATA_DIR",
  "PORTAL_WWW_DIR",
];
const publicKeys = [
  "PORTAL_DOMAIN",
  "PORTAL_APP_ORIGIN",
  "SUPABASE_PUBLIC_URL",
  "SUPABASE_PUBLISHABLE_KEY",
];

export function academyTarget({
  mode,
  root,
  config,
  identity,
  runtime,
  publishable,
  installation_id,
  edition,
  portal_origin,
  expected,
  receipt,
}) {
  const payload = {
    mode,
    root,
    identity: pick(identity, ["version", "browser_directory", ...targetKeys]),
  };
  if (mode === "database") {
    payload.runtime = pick(runtime, [...shared, "POSTGRES_DB"]);
    payload.expected = pick(expected, [
      "installation_id",
      "edition",
      "release_commit",
    ]);
    payload.receipt = {
      version: receipt?.version,
      state: receipt?.state,
      release: pick(receipt?.release, [
        "installation_id",
        "edition",
        "source_revision",
      ]),
    };
  } else if (mode === "install" || mode === "host") {
    payload.config = pick(config, targetKeys);
    payload.runtime = pick(runtime, [
      ...shared,
      ...publicKeys,
      ...(mode === "install"
        ? [
            "GLOBAL_S3_BUCKET",
            "STORAGE_TENANT_ID",
            "SITE_URL",
            "API_EXTERNAL_URL",
          ]
        : []),
    ]);
    Object.assign(payload, {
      publishable,
      installation_id,
      edition,
      portal_origin,
    });
  } else throw new Error("academy_plan_invalid");
  const result = academyPlan("--academy-target", payload);
  if (
    mode === "database"
      ? !/^academy-[0-9a-f]{32}$/i.test(result?.project)
      : result?.ok !== true
  )
    throw new Error("academy_plan_invalid");
  return result;
}
