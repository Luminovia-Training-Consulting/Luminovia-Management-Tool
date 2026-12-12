#!/usr/bin/env node

// Validate human-authored classifications against a versioned PostgreSQL
// catalogue export. Coverage is scoped to the supplied export and its bytes.
import { createHash } from "node:crypto";
import { closeSync, constants, fstatSync, openSync, readSync, statSync } from "node:fs";
import process from "node:process";
import { TextDecoder } from "node:util";

const FORMAT_VERSION = 1;
const MAX_INPUT_BYTES = 16 * 1024 * 1024;
const SCHEMAS = new Set(["public", "private"]);
const OBJECT_KINDS = new Set([
  "schema", "relation", "routine", "policy", "trigger", "constraint",
  "index", "sequence", "extension",
]);
const ROUTINE_KINDS = new Set(["f", "p", "a", "w"]);
const CLASSES = new Set([
  "SQL_KEEP", "RUST_MOVE", "SPLIT", "RETIRE_CANDIDATE", "UNKNOWN",
]);
const REQUIRED_OPTIONS = ["--catalogue", "--classifications"];
const OWNER_OPTION = "--unreviewed-owner";
const OPTIONS = new Set([...REQUIRED_OPTIONS, OWNER_OPTION]);
const USAGE =
  "Usage: node scripts/revamp/check-routine-classification.mjs --catalogue <catalogue.json> --classifications <classifications.json> [--unreviewed-owner <review owner>]";

// Parse pairs so path values are passed to the filesystem verbatim.
function parseArgs(argv) {
  if (argv.length !== 4 && argv.length !== 6) throw new Error(USAGE);
  const paths = new Map();
  for (let index = 0; index < argv.length; index += 2) {
    const [option, path] = argv.slice(index, index + 2);
    if (!OPTIONS.has(option) || paths.has(option) || !path) {
      throw new Error(USAGE);
    }
    paths.set(option, path);
  }
  if (!REQUIRED_OPTIONS.every((option) => paths.has(option))) throw new Error(USAGE);
  const owner = paths.get(OWNER_OPTION);
  if (owner !== undefined && !hasContent(owner)) throw new Error(USAGE);
  return paths;
}

// Check the opened descriptor as well as the path. On POSIX, nonblocking
// open prevents a replacement FIFO from hanging before the descriptor check.
// A one-byte probe detects growth without allocating beyond the input cap.
function readBytes(path, label) {
  expect(statSync(path).isFile(), label, "a regular file");
  const flags = constants.O_RDONLY | (constants.O_NONBLOCK ?? 0);
  const fd = openSync(path, flags);
  try {
    const attributes = fstatSync(fd);
    expect(attributes.isFile(), label, "a regular file");
    const { size } = attributes;
    if (size > MAX_INPUT_BYTES) {
      throw new Error(`${label} exceeds ${MAX_INPUT_BYTES} bytes`);
    }
    const bytes = Buffer.allocUnsafe(size + 1);
    let offset = 0;
    while (offset < bytes.length) {
      const count = readSync(fd, bytes, offset, bytes.length - offset, null);
      if (count === 0) break;
      offset += count;
    }
    if (offset > MAX_INPUT_BYTES) {
      throw new Error(`${label} exceeds ${MAX_INPUT_BYTES} bytes`);
    }
    if (offset !== size) throw new Error(`${label} changed size during read`);
    return bytes.subarray(0, offset);
  } finally {
    closeSync(fd);
  }
}

// Reject malformed UTF-8. An optional UTF-8 BOM is stripped only for JSON
// parsing. The catalogue digest covers every byte, including any BOM.
function readDocument(path, kind) {
  const label = `${kind} ${JSON.stringify(path)}`;
  let bytes;
  try {
    bytes = readBytes(path, label);
  } catch (error) {
    if (error.code) {
      throw new Error(`${label} could not be read (${error.code})`, {
        cause: error,
      });
    }
    throw error;
  }
  let source;
  try {
    source = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    throw new Error(`${label} contains invalid UTF-8`);
  }
  let value;
  try {
    value = JSON.parse(source);
  } catch {
    throw new Error(`${label} contains invalid JSON`);
  }
  return { bytes, value };
}

// Keep validation errors tied to fields without dumping input documents.
function expect(condition, label, description) {
  if (!condition) throw new Error(`${label} must be ${description}`);
}

function isObject(value) {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function isText(value) {
  return typeof value === "string" && value.isWellFormed() && !value.includes("\0");
}

function hasContent(value) {
  return isText(value) && value.trim().length > 0;
}

// JSON array serialization preserves tuple boundaries. PostgreSQL can emit
// quoted identifiers containing spaces and an empty signature for zero args.
function routineKey(schema, name, args, label) {
  expect(SCHEMAS.has(schema), `${label}.schema`, '"public" or "private"');
  expect(isText(name) && name.length > 0, `${label}.name`, "a nonempty name");
  expect(isText(args), `${label} identity arguments`, "a string");
  return JSON.stringify([schema, name, args]);
}

// Validate the producer envelope and object rows. The catalogue's detail field
// holds the full identity arguments, including for extension members.
function readRoutineKeys(catalogue) {
  expect(isObject(catalogue), "catalogue", "an object");
  expect(catalogue.format_version === FORMAT_VERSION, "catalogue.format_version", "1");
  expect(isObject(catalogue.scope), "catalogue.scope", "an object");
  const schemas = catalogue.scope.application_schemas;
  expect(
    Array.isArray(schemas) && schemas.length === SCHEMAS.size &&
      [...SCHEMAS].every((schema) => schemas.includes(schema)),
    "catalogue.scope.application_schemas",
    'the two schemas "public" and "private"',
  );
  expect(Array.isArray(catalogue.objects), "catalogue.objects", "an array");

  const keys = new Set();
  for (const [index, row] of catalogue.objects.entries()) {
    const label = `catalogue.objects[${index}]`;
    expect(isObject(row), label, "an object");
    expect(OBJECT_KINDS.has(row.kind), `${label}.kind`, "a supported object kind");
    expect(isText(row.schema) && row.schema.length > 0, `${label}.schema`, "a nonempty name");
    expect(isText(row.name) && row.name.length > 0, `${label}.name`, "a nonempty name");
    expect(isText(row.detail), `${label}.detail`, "a string");
    expect(isObject(row.data), `${label}.data`, "an object");
    if (row.kind !== "routine") continue;

    expect(ROUTINE_KINDS.has(row.data.kind), `${label}.data.kind`, 'one of "f", "p", "a", or "w"');
    const key = routineKey(row.schema, row.name, row.detail, label);
    if (keys.has(key)) throw new Error(`${label} duplicates a catalogue routine identity`);
    keys.add(key);
  }
  return keys;
}

// Code-unit ordering is independent of the host locale. Sort tuple fields
// individually to retain the literal ordering of names and signatures.
function compareText(left, right) {
  if (left < right) return -1;
  if (left > right) return 1;
  return 0;
}

// Validate a bijection before returning a report. Evidence strings are checked
// for presence here and are left for the reviewer to substantiate.
function buildReport(document, digest, routineKeys, unreviewedOwner) {
  expect(isObject(document), "classifications", "an object");
  expect(document.format_version === FORMAT_VERSION, "classifications.format_version", "1");
  expect(
    typeof document.catalogue_sha256 === "string" &&
      /^[0-9a-f]{64}$/u.test(document.catalogue_sha256),
    "classifications.catalogue_sha256",
    "a lowercase SHA-256 hex digest",
  );
  if (document.catalogue_sha256 !== digest) {
    throw new Error(`Catalogue SHA-256 mismatch (expected ${digest})`);
  }
  expect(Array.isArray(document.records), "classifications.records", "an array");

  const counts = Object.fromEntries([...CLASSES].map((name) => [name, 0]));
  const seen = new Set();
  const unknowns = [];
  for (const [index, row] of document.records.entries()) {
    const label = `classifications.records[${index}]`;
    expect(isObject(row), label, "an object");
    const { schema, name, identity_args, classification, evidence, owner, open_question } = row;
    const key = routineKey(schema, name, identity_args, label);
    if (seen.has(key)) throw new Error(`${label} duplicates a classification identity`);
    if (!routineKeys.has(key)) throw new Error(`${label} identifies a routine absent from the catalogue`);
    expect(CLASSES.has(classification), `${label}.classification`, "a supported classification");
    expect(
      Array.isArray(evidence) && evidence.length > 0 && evidence.every(hasContent),
      `${label}.evidence`,
      "a nonempty array of nonblank references",
    );
    if (classification === "UNKNOWN") {
      expect(hasContent(owner), `${label}.owner`, "a named owner");
      expect(hasContent(open_question), `${label}.open_question`, "a nonblank open question");
      unknowns.push({ schema, name, identity_args, owner, open_question });
    }
    seen.add(key);
    counts[classification] += 1;
  }

  const missingCount = routineKeys.size - seen.size;
  if (missingCount > 0 && unreviewedOwner === undefined) {
    throw new Error(`Missing classifications for ${missingCount} routine(s)`);
  }
  if (unreviewedOwner !== undefined) {
    for (const key of routineKeys) {
      if (seen.has(key)) continue;
      const [schema, name, identity_args] = JSON.parse(key);
      unknowns.push({
        schema,
        name,
        identity_args,
        owner: unreviewedOwner,
        open_question: "Which callers, authorization, data effects and tests establish a classification for this signature?",
      });
    }
    counts.UNKNOWN += missingCount;
  }
  unknowns.sort((left, right) =>
    compareText(left.schema, right.schema) || compareText(left.name, right.name) ||
    compareText(left.identity_args, right.identity_args),
  );
  return {
    format_version: FORMAT_VERSION,
    catalogue_sha256: digest,
    routine_count: routineKeys.size,
    counts,
    ...(unreviewedOwner === undefined ? {} : { unreviewed_count: missingCount }),
    outstanding_unknowns: unknowns,
    cutover_readiness: "not_assessed",
  };
}

// A valid report exits successfully with or without UNKNOWN rows. Errors go
// only to stderr, so a failed run cannot be mistaken for a JSON report.
function main(argv) {
  if (argv.length === 1 && ["--help", "-h"].includes(argv[0])) {
    process.stdout.write(`${USAGE}\n`);
    return;
  }
  const paths = parseArgs(argv);
  const catalogue = readDocument(paths.get("--catalogue"), "catalogue");
  const digest = createHash("sha256").update(catalogue.bytes).digest("hex");
  const routineKeys = readRoutineKeys(catalogue.value);
  const { value } = readDocument(paths.get("--classifications"), "classifications");
  const report = buildReport(value, digest, routineKeys, paths.get(OWNER_OPTION));
  process.stdout.write(`${JSON.stringify(report, null, 2)}\n`);
}

try {
  main(process.argv.slice(2));
} catch (error) {
  process.stderr.write(`Routine classification check failed: ${error.message}\n`);
  process.exitCode = 1;
}
