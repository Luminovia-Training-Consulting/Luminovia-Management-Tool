#!/usr/bin/env node

// Reconcile source-inventory.mjs and catalogue.sql exports by exact public
// routine name. This is offline discovery evidence from caller-supplied files.
import { readFileSync } from "node:fs";
import process from "node:process";
import { TextDecoder } from "node:util";

const USAGE =
  "Usage: node scripts/revamp/reconcile-inventory.mjs --source <source.json> --catalogue <catalogue.json>";
const RPC_KINDS = new Set(["browser-rpc", "edge-rpc"]);
const CANDIDATE_KINDS = new Set([
  ...RPC_KINDS,
  "edge-invoke",
  "realtime-channel",
]);
const ROUTINE_KINDS = new Set(["f", "p", "a", "w"]);
const CATALOGUE_KINDS = {
  objects: new Set([
    "schema",
    "relation",
    "routine",
    "policy",
    "trigger",
    "constraint",
    "index",
    "sequence",
    "extension",
  ]),
  grants: new Set(["schema", "relation", "routine", "column", "future_default"]),
};

// Keep CLI paths as native filesystem strings, including Windows drive paths.
function parseArgs(argv) {
  const paths = new Map();
  for (let index = 0; index < argv.length; index += 2) {
    const flag = argv[index];
    const value = argv[index + 1];
    if (!["--source", "--catalogue"].includes(flag) || paths.has(flag)) {
      throw new Error(`Unknown or repeated option ${JSON.stringify(flag)}`);
    }
    if (!value || value.startsWith("--")) {
      throw new Error(`Missing path for ${flag}`);
    }
    paths.set(flag, value);
  }
  if (paths.size !== 2) throw new Error(USAGE);
  return paths;
}

// TextDecoder strips BOMs and rejects malformed bytes. Recognize BOM-marked
// UTF-16LE as well as UTF-8 for files redirected by Windows PowerShell.
function readJson(file, label) {
  const bytes = readFileSync(file);
  const encoding =
    bytes[0] === 0xff && bytes[1] === 0xfe ? "utf-16le" : "utf-8";
  let content;
  try {
    content = new TextDecoder(encoding, { fatal: true }).decode(bytes);
  } catch {
    throw new Error(
      `${label} ${JSON.stringify(file)} contains invalid ${encoding} text`,
    );
  }
  try {
    return JSON.parse(content);
  } catch (error) {
    throw new Error(
      `${label} ${JSON.stringify(file)} contains invalid JSON: ${error.message}`,
      { cause: error },
    );
  }
}

// Report the precise producer field or array entry that failed validation.
function expect(condition, field, description) {
  if (!condition) throw new Error(`${field} must be ${description}`);
}

function isObject(value) {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function isStringArray(value) {
  return Array.isArray(value) && value.every((item) => typeof item === "string");
}

// Source records can share a path and line. Keep each occurrence, including
// empty string literals, which are distinct from the producer's null sentinel.
function validateSource(source) {
  expect(isObject(source), "source", "an object");
  expect(
    typeof source.revision === "string" &&
      /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/u.test(source.revision),
    "source.revision",
    "a full lowercase Git object ID",
  );
  expect(isObject(source.scope), "source.scope", "an object");
  expect(
    isStringArray(source.scope.roots),
    "source.scope.roots",
    "an array of strings",
  );
  expect(
    typeof source.scope.includesTests === "boolean",
    "source.scope.includesTests",
    "a boolean",
  );
  expect(typeof source.scope.note === "string", "source.scope.note", "a string");

  for (const field of ["candidates", "edgeEntrypoints"]) {
    const records = source[field];
    expect(Array.isArray(records), `source.${field}`, "an array");
    for (const [index, site] of records.entries()) {
      const label = `source.${field}[${index}]`;
      expect(isObject(site), label, "an object");
      expect(
        typeof site.path === "string" && site.path.length > 0,
        `${label}.path`,
        "a nonempty string",
      );
      expect(
        Number.isSafeInteger(site.line) && site.line > 0,
        `${label}.line`,
        "a positive safe integer",
      );
      if (field === "edgeEntrypoints") {
        expect(site.kind === "deno-serve", `${label}.kind`, '"deno-serve"');
        expect(site.name === null, `${label}.name`, "null");
      } else {
        expect(
          CANDIDATE_KINDS.has(site.kind),
          `${label}.kind`,
          "a supported source candidate kind",
        );
        expect(
          site.name === null || typeof site.name === "string",
          `${label}.name`,
          "a string or null",
        );
      }
    }
  }
}

// Validate the versioned envelope and row identities. Catalogue data outside
// the routine kind is opaque to this join, including the grant ACL payloads.
function validateCatalogue(catalogue) {
  expect(isObject(catalogue), "catalogue", "an object");
  expect(catalogue.format_version === 1, "catalogue.format_version", "1");
  expect(isObject(catalogue.scope), "catalogue.scope", "an object");
  for (const field of ["application_schemas", "boundary_relations", "limits"]) {
    expect(
      isStringArray(catalogue.scope[field]),
      `catalogue.scope.${field}`,
      "an array of strings",
    );
  }
  expect(
    typeof catalogue.scope.extensions === "string",
    "catalogue.scope.extensions",
    "a string",
  );

  const identities = new Set();
  for (const [field, kinds] of Object.entries(CATALOGUE_KINDS)) {
    expect(Array.isArray(catalogue[field]), `catalogue.${field}`, "an array");
    for (const [index, row] of catalogue[field].entries()) {
      const label = `catalogue.${field}[${index}]`;
      expect(isObject(row), label, "an object");
      expect(
        kinds.has(row.kind),
        `${label}.kind`,
        "a supported catalogue row kind",
      );
      const globalGrant = field === "grants" && row.kind === "future_default";
      const hasSchema = typeof row.schema === "string" && row.schema.length > 0;
      expect(
        hasSchema || (globalGrant && row.schema === null),
        `${label}.schema`,
        globalGrant ? "a nonempty string or null" : "a nonempty string",
      );
      expect(
        typeof row.name === "string" && row.name.length > 0,
        `${label}.name`,
        "a nonempty string",
      );
      expect(typeof row.detail === "string", `${label}.detail`, "a string");
      expect(isObject(row.data), `${label}.data`, "an object");
      if (field !== "objects" || row.kind !== "routine") continue;
      expect(
        ROUTINE_KINDS.has(row.data.kind),
        `${label}.data.kind`,
        'one of "f", "p", "a", or "w"',
      );
      const identity = JSON.stringify([row.schema, row.name, row.detail]);
      if (identities.has(identity)) {
        throw new Error(`${label} duplicates routine identity ${identity}`);
      }
      identities.add(identity);
    }
  }
}

// Code-unit ordering is independent of the host locale. Source locations keep
// the producer's order and multiplicity, even when sites share a line.
function compareText(left, right) {
  return left < right ? -1 : left > right ? 1 : 0;
}

// Group catalogue identities by exact literal name. Keep the candidate and
// catalogue presence states distinct because a name can have zero call sites.
function reconcile(source, catalogue) {
  const publicRoutines = catalogue.objects
    .filter((row) => row.kind === "routine" && row.schema === "public")
    .map(({ schema, name, detail, data }) => ({
      schema,
      name,
      detail,
      kind: data.kind,
    }))
    .sort(
      (left, right) =>
        compareText(left.name, right.name) ||
        compareText(left.detail, right.detail),
    );
  const byName = new Map();
  for (const routine of publicRoutines) {
    if (!byName.has(routine.name)) byName.set(routine.name, []);
    byName.get(routine.name).push(routine);
  }

  const namesWithCandidates = new Set();
  const candidates = source.candidates.map((site) => {
    if (!RPC_KINDS.has(site.kind)) return site;
    if (site.name === null) {
      return {
        ...site,
        reconciliation: { status: "dynamic-name", routines: [] },
      };
    }
    const routines = byName.get(site.name) ?? [];
    if (routines.length > 0) namesWithCandidates.add(site.name);
    const status =
      ["unmatched", "unique-name"][routines.length] ?? "overloaded-name";
    return { ...site, reconciliation: { status, routines } };
  });

  return {
    format_version: 1,
    source: { revision: source.revision, scope: source.scope },
    catalogue: {
      format_version: catalogue.format_version,
      scope: catalogue.scope,
    },
    caveats: [
      "Matches use exact, case-sensitive names of public catalogue routines. A match can include any pg_proc routine kind.",
      "Source candidates are syntactic evidence. Overload resolution, argument compatibility, runtime routing, deployment, permissions, and external consumers require separate evidence.",
      "no-static-call-candidate-found describes the supplied source inventory only. Determining whether a routine is unused requires separate evidence.",
      "The caller is responsible for pairing the source revision with the intended catalogue replay.",
    ],
    candidates,
    edgeEntrypoints: source.edgeEntrypoints,
    public_routines: publicRoutines.map((routine) => ({
      ...routine,
      static_call_state: namesWithCandidates.has(routine.name)
        ? "static-name-candidate-present"
        : "no-static-call-candidate-found",
    })),
  };
}

// Complete both input checks before writing the sole JSON document to stdout.
try {
  const argv = process.argv.slice(2);
  if (argv.length === 1 && ["--help", "-h"].includes(argv[0])) {
    process.stdout.write(USAGE + "\n");
  } else {
    const paths = parseArgs(argv);
    const source = readJson(paths.get("--source"), "source inventory");
    validateSource(source);
    const catalogue = readJson(paths.get("--catalogue"), "catalogue inventory");
    validateCatalogue(catalogue);
    process.stdout.write(
      JSON.stringify(reconcile(source, catalogue), null, 2) + "\n",
    );
  }
} catch (error) {
  process.stderr.write(`Inventory reconciliation failed: ${error.message}\n`);
  process.exitCode = 1;
}
