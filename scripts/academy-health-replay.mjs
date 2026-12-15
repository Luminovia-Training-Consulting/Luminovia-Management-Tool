// Only loaded by replay-capable installations without a configured operator.
import { isIPv4 } from "node:net";
const digest = /^[a-f0-9]{64}$/;
const privateServices = [
  "db",
  "auth",
  "rest",
  "realtime",
  "storage",
  "functions",
  "api-gw",
  "mail-relay",
];
const ingressServices = ["api-ingress", "web"];
const optionalServices = ["mailpit", "notification-mail"];
function mountsExpectedPath(record, destination, source, writable) {
  const matching = record.mounts.filter(
    (mount) => mount.Destination === destination,
  );
  return (
    matching.length === 1 &&
    matching[0].Type === "bind" &&
    matching[0].Source === source &&
    matching[0].RW === writable
  );
}

function serviceState(records, service, context) {
  const entries = records.filter((record) => record.service === service);
  if (!entries.length) return "missing";
  if (entries.length !== 1) return "ownership_mismatch";
  const [record] = entries;
  if (
    record.project !== context.project ||
    !digest.test(record.id) ||
    !/@sha256:[a-f0-9]{64}$/.test(record.image)
  )
    return "ownership_mismatch";
  if (record.status !== "running") return "stopped";

  if (
    Object.keys(record.networks ?? {}).join() !== `${context.project}-backend`
  )
    return "ownership_mismatch";
  const published = Object.entries(record.ports ?? {}).filter(
    ([, bindings]) => bindings?.length,
  );
  if (service === "web") {
    if (
      !isIPv4(context.bindAddress) ||
      published.length !== 2 ||
      ["80", "443"].some(
        (port) =>
          !published.some(
            ([key, bindings]) =>
              key === `${port}/tcp` &&
              bindings.length === 1 &&
              bindings[0].HostIp === context.bindAddress &&
              bindings[0].HostPort === port,
          ),
      )
    )
      return "ownership_mismatch";
  } else if (published.length) return "ownership_mismatch";
  const mount = context.boundMounts[service];
  if (mount && !mountsExpectedPath(record, ...mount))
    return "ownership_mismatch";

  // The ingress pair has no Docker HEALTHCHECK. Its running state is only
  // a process witness; backend services must report healthy.
  if (ingressServices.includes(service) || service === "notification-mail")
    return "running";
  return record.health === "healthy" ? "healthy" : "unhealthy";
}

function quotaCapacity(used, limit) {
  if (!Number.isSafeInteger(used) || used < 0)
    return { state: "unavailable", used: null, limit };
  const state =
    used < limit
      ? "available"
      : used === limit
        ? "at_capacity"
        : "over_capacity";
  return { state, used, limit };
}

export function replayTopology(records, context, expectIngress) {
  const availableOptionalServices = optionalServices.filter((service) =>
    records.some((row) => row.service === service),
  );
  const ingressExpected =
    expectIngress ||
    records.some(
      (row) =>
        ingressServices.includes(row.service) && row.status === "running",
    );
  const watched = [
    ...privateServices,
    ...availableOptionalServices,
    ...(ingressExpected ? ingressServices : []),
  ];
  const services = Object.fromEntries(
    watched.map((service) => [
      service,
      serviceState(records, service, context),
    ]),
  );
  const expectedServices = [
    ...privateServices,
    ...ingressServices,
    ...optionalServices,
  ];
  // Optional profiles may be stopped, but an observed ownership or network
  // violation must degrade the whole installation even in those profiles.
  const topology =
    records.every(
      (record) =>
        expectedServices.includes(record.service) &&
        record.project === context.project,
    ) && !Object.values(services).includes("ownership_mismatch")
      ? "recognised"
      : "ownership_mismatch";
  return { services, topology };
}

export function replayReport({
  expected_ledger,
  services,
  topology,
  current,
  expected,
  limits,
  licence_status,
  staged_licence,
  target_mismatch,
  backup,
}) {
  const quotas = {
    seats: quotaCapacity(null, limits.seat_count),
    storage: quotaCapacity(null, limits.storage_bytes),
    api_requests_per_minute: limits.api_requests_per_minute,
  };
  let database = {
    state: "unavailable",
    migration_ledger: null,
    course_access: null,
  };
  if (target_mismatch) database.state = "target_mismatch";
  if (current) {
    try {
      const databaseLicenceState =
        current.licence_status === "scheduled"
          ? "not-yet-valid"
          : current.licence_status;
      if (
        current.installation_id !== expected.installation_id ||
        current.edition !== expected.edition ||
        current.release_commit !== expected.release_commit ||
        databaseLicenceState !== licence_status
      )
        throw new Error("academy_status_target_mismatch");
      const ledger = current.migration_ledger;
      const complete =
        Number.isSafeInteger(ledger?.count) &&
        ledger.count > 0 &&
        typeof ledger.last_version === "string" &&
        /^[0-9]{14}$/.test(ledger.last_version);
      const usage = current.quota_usage;
      const ledgerState = !complete
        ? "missing_ledger"
        : ledger.count === expected_ledger.count &&
            ledger.last_version === expected_ledger.last_version &&
            ledger.sha256 === expected_ledger.sha256
          ? "verified"
          : "ledger_mismatch";
      quotas.seats = quotaCapacity(usage?.occupied_seats, limits.seat_count);
      quotas.storage = quotaCapacity(
        usage?.used_storage_bytes,
        limits.storage_bytes,
      );
      const access = ["active", "grace"].includes(current.course_access_status)
        ? current.course_access_status
        : null;
      database = {
        state: ledgerState,
        migration_ledger: complete
          ? { count: ledger.count, last_version: ledger.last_version }
          : null,
        course_access: access,
      };
    } catch (error) {
      if (error.message === "academy_status_target_mismatch")
        database.state = "target_mismatch";
    }
  }
  const fileValidation =
    services.functions === "healthy" ? "format-only" : "unverified";
  const healthy =
    staged_licence !== "target_mismatch" &&
    licence_status === "active" &&
    database.state === "verified" &&
    database.course_access === "active" &&
    quotas.seats.state === "available" &&
    quotas.storage.state === "available" &&
    fileValidation === "format-only" &&
    backup.state === "fresh" &&
    topology === "recognised" &&
    Object.keys(services)
      .filter((service) => !optionalServices.includes(service))
      .every(
        (service) =>
          services[service] === "running" || services[service] === "healthy",
      );
  return {
    status: healthy ? "healthy" : "degraded",
    file_validation: fileValidation,
    database,
    quotas,
  };
}
