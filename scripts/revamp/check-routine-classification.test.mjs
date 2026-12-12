import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { test } from "node:test";

const cli = fileURLToPath(
  new URL("./check-routine-classification.mjs", import.meta.url),
);

test("an exact partial cohort can generate an explicit queue for unreviewed overloads", (context) => {
  const directory = mkdtempSync(join(tmpdir(), "revamp-classification-"));
  context.after(() => rmSync(directory, { recursive: true, force: true }));
  const catalogue = JSON.stringify({
    format_version: 1,
    scope: { application_schemas: ["public", "private"] },
    objects: ["arg uuid", "arg text", ""].map((detail) => ({
      kind: "routine",
      schema: "public",
      name: "routine",
      detail,
      data: { kind: "f" },
    })),
  });
  const cataloguePath = join(directory, "catalogue.json");
  const cohortPath = join(directory, "cohort.json");
  writeFileSync(cataloguePath, catalogue);
  const cohort = {
    format_version: 1,
    catalogue_sha256: createHash("sha256").update(catalogue).digest("hex"),
    records: [
      {
        schema: "public",
        name: "routine",
        identity_args: "arg uuid",
        classification: "SQL_KEEP",
        evidence: ["fixture classification"],
      },
      {
        schema: "public",
        name: "routine",
        identity_args: "arg text",
        classification: "UNKNOWN",
        evidence: ["fixture unresolved"],
        owner: "Prior reviewer",
        open_question: "Does this overload have external callers?",
      },
    ],
  };
  writeFileSync(cohortPath, JSON.stringify(cohort));
  const run = (...args) =>
    spawnSync(
      process.execPath,
      [
        cli,
        "--catalogue",
        cataloguePath,
        "--classifications",
        cohortPath,
        ...args,
      ],
      { encoding: "utf8" },
    );

  const strict = run();
  assert.equal(strict.status, 1);
  assert.match(strict.stderr, /Missing classifications for 1 routine/);

  const queued = run("--unreviewed-owner", "Database review");
  assert.equal(queued.status, 0, queued.stderr);
  const report = JSON.parse(queued.stdout);
  assert.equal(report.unreviewed_count, 1);
  assert.equal(report.counts.SQL_KEEP, 1);
  assert.equal(report.counts.UNKNOWN, 2);
  assert.deepEqual(
    report.outstanding_unknowns.map(({ identity_args, owner }) => [
      identity_args,
      owner,
    ]),
    [
      ["", "Database review"],
      ["arg text", "Prior reviewer"],
    ],
  );
  assert.equal(report.cutover_readiness, "not_assessed");
  assert.equal(run("--unreviewed-owner", " ").status, 1);

  writeFileSync(cataloguePath, catalogue + "\n");
  const mismatched = run("--unreviewed-owner", "Database review");
  assert.equal(mismatched.status, 1);
  assert.match(mismatched.stderr, /Catalogue SHA-256 mismatch/);
});
