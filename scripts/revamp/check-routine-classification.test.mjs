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

test("direct wrapper preview is opt-in, exact, deterministic, and preserves review states", (context) => {
  const directory = mkdtempSync(join(tmpdir(), "revamp-wrapper-preview-"));
  context.after(() => rmSync(directory, { recursive: true, force: true }));
  const routine = (schema, name, detail, definition, overrides = {}) => ({
    kind: "routine",
    schema,
    name,
    detail,
    data: {
      kind: "f",
      language: "sql",
      security_definer: false,
      extension: null,
      returns_set: false,
      result: "jsonb",
      volatility: "s",
      configuration: ['search_path=""'],
      owner: "postgres",
      definition,
      ...overrides,
    },
  });
  const wrapper = (name, detail, body, overrides = {}) => routine(
    "public",
    name,
    detail,
    `CREATE FUNCTION public.${name}() AS $function$ ${body} $function$`,
    overrides,
  );
  const privateRoutine = (name, detail, overrides = {}) => routine(
    "private",
    name,
    detail,
    `CREATE FUNCTION private.${name}() AS $function$ SELECT 1 $function$`,
    overrides,
  );
  const objects = [
    wrapper("alpha", "", "SELECT private.alpha()"),
    privateRoutine("alpha", ""),
    wrapper("beta", "p_value integer, p_label text", "SELECT private.beta(p_value, p_label)", {
      volatility: "v",
      result: "integer",
    }),
    privateRoutine("beta", "p_value integer, p_label text", {
      volatility: "v",
      result: "integer",
      security_definer: true,
    }),
    wrapper("delta", "p_id uuid", "SELECT private.delta(p_id)"),
    privateRoutine("delta", "p_id uuid"),
    wrapper("gamma", "p_id uuid", "SELECT private.gamma(p_id)"),
    privateRoutine("gamma", "p_id uuid"),
    wrapper("missing_private", "", "SELECT private.missing_private()"),
    wrapper("overloaded", "p_id uuid", "SELECT private.overloaded(p_id)"),
    privateRoutine("overloaded", "p_id text"),
    wrapper("quoted_lower", '"p_id" uuid', "SELECT private.quoted_lower(p_id)"),
    privateRoutine("quoted_lower", '"p_id" uuid'),
    wrapper("quoted_upper", '"P_id" uuid', "SELECT private.quoted_upper(P_id)"),
    privateRoutine("quoted_upper", '"P_id" uuid'),
    wrapper("named_timestamp", "p_when timestamp with time zone", "SELECT private.named_timestamp(p_when)"),
    privateRoutine("named_timestamp", "p_when timestamp with time zone"),
    wrapper("unnamed_double", "double precision", "SELECT private.unnamed_double(double)"),
    privateRoutine("unnamed_double", "double precision"),
    wrapper("unnamed_varying", "character varying", "SELECT private.unnamed_varying(character)"),
    privateRoutine("unnamed_varying", "character varying"),
    wrapper("different_target", "p_id uuid", "SELECT private.other_target(p_id)"),
    privateRoutine("different_target", "p_id uuid"),
    wrapper("reordered", "p_first uuid, p_second uuid", "SELECT private.reordered(p_second, p_first)"),
    privateRoutine("reordered", "p_first uuid, p_second uuid"),
    wrapper("modified", "p_id uuid", "SELECT private.modified(p_id::text)"),
    privateRoutine("modified", "p_id uuid"),
    wrapper("literal", "", "SELECT private.literal('fixed')"),
    privateRoutine("literal", ""),
    wrapper("different_result", "", "SELECT private.different_result()", { result: "text" }),
    privateRoutine("different_result", ""),
    wrapper("different_volatility", "", "SELECT private.different_volatility()", { volatility: "v" }),
    privateRoutine("different_volatility", ""),
    wrapper("unsafe_path", "", "SELECT private.unsafe_path()", { configuration: ["search_path=public"] }),
    privateRoutine("unsafe_path", ""),
    wrapper("definer", "", "SELECT private.definer()", { security_definer: true }),
    privateRoutine("definer", ""),
    wrapper("extension_member", "", "SELECT private.extension_member()", { extension: "postgis" }),
    privateRoutine("extension_member", ""),
    wrapper("set_return", "", "SELECT private.set_return()", { returns_set: true }),
    privateRoutine("set_return", "", { returns_set: true }),
    wrapper("standard_return", "", "RETURN private.standard_return()"),
    privateRoutine("standard_return", ""),
    wrapper("ambiguous", "", "WITH x AS (SELECT 1) SELECT private.ambiguous()"),
    privateRoutine("ambiguous", ""),
  ];
  const catalogueValue = {
    format_version: 1,
    scope: { application_schemas: ["public", "private"] },
    objects,
    grants: [
      {
        kind: "routine",
        schema: "public",
        name: "alpha",
        detail: "",
        data: { entries: [{ grantee: "authenticated", privilege: "EXECUTE" }] },
      },
    ],
  };
  const catalogue = JSON.stringify(catalogueValue);
  const cataloguePath = join(directory, "catalogue.json");
  const cohortPath = join(directory, "cohort.json");
  writeFileSync(cataloguePath, catalogue);
  const cohort = {
    format_version: 1,
    catalogue_sha256: createHash("sha256").update(catalogue).digest("hex"),
    records: [
      {
        schema: "public",
        name: "alpha",
        identity_args: "",
        classification: "SQL_KEEP",
        evidence: ["Existing manual decision"],
      },
      {
        schema: "public",
        name: "delta",
        identity_args: "p_id uuid",
        classification: "UNKNOWN",
        evidence: ["Explicitly unresolved signature"],
        owner: "Reviewer",
        open_question: "Are external consumers known?",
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

  const defaultRun = run();
  assert.equal(defaultRun.status, 1);
  assert.match(defaultRun.stderr, /Missing classifications for/);

  const queuedRun = run("--unreviewed-owner", "Database review");
  assert.equal(queuedRun.status, 0, queuedRun.stderr);
  const defaultReport = JSON.parse(queuedRun.stdout);
  assert.equal("direct_wrapper_candidates" in defaultReport, false);

  const previewRun = run("--unreviewed-owner", "Database review", "--direct-wrapper-candidates");
  assert.equal(previewRun.status, 0, previewRun.stderr);
  const preview = JSON.parse(previewRun.stdout);
  assert.deepEqual(
    { ...preview, direct_wrapper_candidates: undefined },
    { ...defaultReport, direct_wrapper_candidates: undefined },
  );
  const withoutPreview = { ...preview };
  delete withoutPreview.direct_wrapper_candidates;
  assert.equal(`${JSON.stringify(withoutPreview, null, 2)}\n`, queuedRun.stdout);
  const candidates = preview.direct_wrapper_candidates;
  assert.equal(candidates.catalogue_sha256, cohort.catalogue_sha256);
  assert.equal(candidates.count, 5);
  assert.deepEqual(
    candidates.candidates.map(({ name, review_status, classification }) => [
      name,
      review_status,
      classification ?? null,
    ]),
    [
      ["alpha", "explicit_classification", "SQL_KEEP"],
      ["beta", "unreviewed_absent", null],
      ["delta", "explicit_classification", "UNKNOWN"],
      ["gamma", "unreviewed_absent", null],
      ["named_timestamp", "unreviewed_absent", null],
    ],
  );
  assert.deepEqual(candidates.candidates[0].security.declared_acl, [
    { grantee: "authenticated", privilege: "EXECUTE" },
  ]);
  assert.equal(candidates.candidates[1].private_target.security_definer, true);

  const reorderedCatalogue = JSON.stringify({
    ...catalogueValue,
    objects: [...objects].reverse(),
  });
  writeFileSync(cataloguePath, reorderedCatalogue);
  const reorderedCohort = {
    ...cohort,
    catalogue_sha256: createHash("sha256").update(reorderedCatalogue).digest("hex"),
  };
  writeFileSync(cohortPath, JSON.stringify(reorderedCohort));
  const reorderedRun = run("--unreviewed-owner", "Database review", "--direct-wrapper-candidates");
  assert.equal(reorderedRun.status, 0, reorderedRun.stderr);
  assert.deepEqual(
    JSON.parse(reorderedRun.stdout).direct_wrapper_candidates.candidates.map(({ name }) => name),
    ["alpha", "beta", "delta", "gamma", "named_timestamp"],
  );

  const duplicatedCatalogue = JSON.stringify({
    ...catalogueValue,
    objects: [...objects, objects[0]],
  });
  writeFileSync(cataloguePath, duplicatedCatalogue);
  writeFileSync(cohortPath, JSON.stringify({
    ...cohort,
    catalogue_sha256: createHash("sha256").update(duplicatedCatalogue).digest("hex"),
  }));
  const duplicated = run("--unreviewed-owner", "Database review", "--direct-wrapper-candidates");
  assert.equal(duplicated.status, 1);
  assert.match(duplicated.stderr, /duplicates a catalogue routine identity/);
  assert.equal(run("--direct-wrapper-candidates", "--direct-wrapper-candidates").status, 1);
});
