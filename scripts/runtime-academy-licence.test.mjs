/** A disposable vendor key verifies authenticity and expiry without provisioning an installation. */
import assert from "node:assert/strict";
import { generateKeyPairSync, randomUUID } from "node:crypto";
import { spawnSync } from "node:child_process";
import {
  offlineAcademyOperator,
  buildOfflineRustTool,
} from "./academy-operator-bin.mjs";
import test from "node:test";
import { prepareAcademyInstallation } from "./testing/academy-installation.mjs";
import {
  signAcademyLicence,
  verifyAcademyLicence,
} from "./academy-licence.mjs";

const vendor = generateKeyPairSync("ed25519");
const terms = {
  installation_id: randomUUID(),
  edition: "customer-self-hosted",
  release_commit: "ab".repeat(20),
  issued_at: "2026-11-21T00:00:00.000Z",
  starts_at: "2026-11-22T00:00:00.000Z",
  expires_at: "2026-12-22T00:00:00.000Z",
  grace_until: "2026-12-29T00:00:00.000Z",
  modules: ["lms"],
  limits: {
    seat_count: 30,
    storage_bytes: 300000000,
    api_requests_per_minute: 60,
  },
};

test("valid signature binds an exact dedicated installation, edition and artefact", () => {
  const envelope = signAcademyLicence(terms, vendor.privateKey);
  const clock = Date.parse(terms.starts_at);
  const read = (expected) =>
    verifyAcademyLicence(envelope, vendor.publicKey, expected, clock);
  assert.deepEqual(read(terms), { state: "active", terms });
  for (const change of [
    { installation_id: randomUUID() },
    { edition: "customer-managed" },
    { release_commit: "12".repeat(20) },
  ])
    assert.throws(
      () => read({ ...terms, ...change }),
      /^Error: academy_licence_rejected$/,
    );
});

test("reject untrusted signer, tampered payload and unsupported modules", () => {
  const envelope = signAcademyLicence(terms, vendor.privateKey);
  const [, signature] = envelope.split(".");
  const altered = Buffer.from(
    JSON.stringify({ ...terms, limits: { ...terms.limits, seat_count: 3000 } }),
    "utf8",
  ).toString("base64url");
  assert.throws(
    () =>
      verifyAcademyLicence(altered + "." + signature, vendor.publicKey, terms),
    /^Error: academy_licence_rejected$/,
  );
  const untrusted = generateKeyPairSync("ed25519");
  assert.throws(
    () => verifyAcademyLicence(envelope, untrusted.publicKey, terms),
    /^Error: academy_licence_rejected$/,
  );
  assert.throws(
    () =>
      signAcademyLicence(
        { ...terms, modules: ["lms", "finance"] },
        vendor.privateKey,
      ),
    /terms/,
  );
  assert.throws(
    () =>
      signAcademyLicence(
        { ...terms, grace_until: "2027-02-01T00:00:00.000Z" },
        vendor.privateKey,
      ),
    /^Error: academy_licence_terms$/,
  );
});

test("expiry and grace return states and never mutate the signed limits", () => {
  const envelope = signAcademyLicence(terms, vendor.privateKey);
  for (const [time, state] of [
    [Date.parse(terms.starts_at) - 1, "not-yet-valid"],
    [Date.parse(terms.starts_at), "active"],
    [Date.parse(terms.expires_at), "grace"],
    [Date.parse(terms.grace_until), "expired"],
  ])
    assert.deepEqual(
      verifyAcademyLicence(envelope, vendor.publicKey, terms, time),
      { state, terms },
    );
});

test("first administrator setup requires a UUID and the exact database receipt", async () => {
  const administrator = randomUUID();
  const options = {
    envelope: signAcademyLicence(terms, vendor.privateKey),
    publicKey: vendor.publicKey,
    expected: terms,
    now: Date.parse(terms.starts_at),
  };
  const dbState = {
    installation_id: terms.installation_id,
    edition: terms.edition,
    licence_status: "active",
    customer_ready: false,
  };
  const prepare = (firstAdministrator, executeSql) =>
    prepareAcademyInstallation({ ...options, firstAdministrator }, executeSql);
  await assert.rejects(
    prepare("not an Auth UUID", () =>
      assert.fail("invalid inputs must not reach the database"),
    ),
    /administrator_id_invalid/,
  );
  await assert.rejects(
    prepare(administrator, () => JSON.stringify(dbState)),
    /confirmation_failed/,
  );
  const expected = { ...dbState, first_administrator: administrator };
  assert.deepEqual(
    await prepare(administrator.toUpperCase(), (sql) => {
      assert.match(sql, /private\.bootstrap_academy_first_administrator/);
      assert.ok(sql.includes(administrator));
      assert.ok(sql.includes(terms.release_commit));
      return JSON.stringify(expected);
    }),
    expected,
  );
});

test("the deployed operator cannot generate or read a psql fixture", () => {
  const snapshot = [
    JSON.stringify({
      installation_id: terms.installation_id,
      edition: terms.edition,
      release_commit: terms.release_commit,
      operational: false,
    }),
    JSON.stringify({
      ...terms,
      licence_starts_at: terms.starts_at,
      licence_expires_at: terms.expires_at,
      licence_grace_until: terms.grace_until,
      access_release: terms.release_commit,
      database_time: terms.starts_at,
    }),
    "absent",
    "inventory-end",
  ];
  const commands = [
    [
      "--inventory-plan",
      JSON.stringify({ terms, exact: true, operational: false }),
    ],
    ["--read-inventory", snapshot.join("\n")],
  ];
  const fixture = buildOfflineRustTool(
    "--example",
    "academy_inventory_fixture",
  );
  for (const [mode, input] of commands) {
    const run = (binary) =>
      spawnSync(binary, [mode], { input, encoding: "utf8", env: {} });
    const isolated = run(fixture);
    assert.equal(isolated.status, 0, isolated.stderr);
    const result = JSON.parse(isolated.stdout);
    if (mode === "--read-inventory")
      assert.equal(result.licence_status, "active");
    else assert.ok(result.sql.length > 0);
    const deployed = run(offlineAcademyOperator());
    assert.equal(deployed.status, 1);
    assert.equal(deployed.stdout, "");
  }
});
