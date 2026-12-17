/** Verify retired local-preview-admin is absent and local-bootstrap preserves existing accounts safely. */
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { test } from "node:test";
import {
  ensureLocalAccounts,
  LOCAL_TEST_DEFAULT_PASSWORD,
  localBootstrapPassword,
} from "./local-bootstrap.mjs";

test("retired local-preview-admin script is absent and local bootstrap enforces strong loop-only defaults", () => {
  assert.equal(
    existsSync(new URL("./local-preview-admin.mjs", import.meta.url)),
    false,
  );
  assert.equal(localBootstrapPassword(undefined, 0), LOCAL_TEST_DEFAULT_PASSWORD);
  assert.equal(localBootstrapPassword(undefined, 1), undefined);
  assert.equal(localBootstrapPassword("existing-saved-password", 2), "existing-saved-password");
  assert.notEqual(LOCAL_TEST_DEFAULT_PASSWORD, "admin");
  assert.ok(LOCAL_TEST_DEFAULT_PASSWORD.length >= 32);
});

test("ensureLocalAccounts preserves existing accounts without re-seeding", async () => {
  const writes = [];
  let seeded = 0;
  const result = await ensureLocalAccounts({
    apiUrl: "http://127.0.0.1:54321",
    serviceRoleKey: "fictional-service-key",
    projectId: "luminovia-portal",
    markerPath: ".local/bootstrap.json",
    seed: async () => {
      seeded++;
    },
    log: () => {},
    request: async () =>
      Response.json({
        users: [{ id: "00000000-0000-4000-a000-000000000001" }],
      }),
    write: (path, contents) => writes.push({ path, contents }),
    now: () => "2026-12-01T00:00:00.000Z",
  });

  assert.deepEqual(result, { seeded: false, existingDataPreserved: true });
  assert.equal(seeded, 0);
  assert.equal(writes.length, 1);
  assert.deepEqual(JSON.parse(writes[0].contents), {
    projectId: "luminovia-portal",
    createdAt: "2026-12-01T00:00:00.000Z",
    existingDataPreserved: true,
  });
});

test("ensureLocalAccounts seeds only when the local Auth instance is empty", async () => {
  let seeded = 0;
  const result = await ensureLocalAccounts({
    apiUrl: "http://127.0.0.1:54321",
    serviceRoleKey: "fictional-service-key",
    projectId: "luminovia-portal",
    markerPath: ".local/bootstrap.json",
    seed: async () => {
      seeded++;
    },
    log: () => {},
    request: async () => Response.json({ users: [] }),
    write: () => {},
    now: () => "2026-12-01T00:00:00.000Z",
  });

  assert.deepEqual(result, { seeded: true, existingDataPreserved: false });
  assert.equal(seeded, 1);
  assert.match(
    readFileSync(new URL("./local-bootstrap.mjs", import.meta.url), "utf8"),
    /never choose|only choose the local default for a verified empty Auth instance/,
  );
});
