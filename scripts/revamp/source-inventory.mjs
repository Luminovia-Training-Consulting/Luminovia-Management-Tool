#!/usr/bin/env node

// Inventory static Supabase call candidates from a pinned Git tree. Includes
// tests under the two source roots. The AST does not resolve receiver types,
// aliases, deployments or database dependencies. Git paths and source blobs
// must be valid UTF-8; invalid encodings fail the inventory closed.
import { execFileSync, spawnSync } from "node:child_process";
import { TextDecoder } from "node:util";
import process from "node:process";
import ts from "typescript";

const ROOTS = ["src", "supabase/functions"];
const USAGE =
  "Usage: node scripts/revamp/source-inventory.mjs --revision <commit-ish> [--repo <path>]";
const utf8 = new TextDecoder("utf-8", { fatal: true });
const MAX_BUFFER = 256 * 1024 * 1024;

function options(argv) {
  const values = new Map();
  for (let index = 0; index < argv.length; index += 2) {
    const flag = argv[index];
    const value = argv[index + 1];
    if (!["--revision", "--repo"].includes(flag) || values.has(flag)) {
      throw new Error("Unknown or repeated option: " + flag);
    }
    if (!value || value.startsWith("--")) {
      throw new Error("Missing value for " + flag);
    }
    values.set(flag, value);
  }
  if (!values.has("--revision")) throw new Error(USAGE);
  return values;
}

// Disable replacement objects so a commit ID always selects its stored tree.
function git(repo, ...command) {
  return utf8.decode(
    execFileSync("git", ["--no-replace-objects", "-C", repo, ...command], {
      stdio: ["ignore", "pipe", "pipe"],
      maxBuffer: MAX_BUFFER,
    }),
  );
}

// Read all requested regular blobs through one Git process. Batch records are
// parsed by byte size so source newlines and NUL bytes cannot shift boundaries.
function readBlobs(repo, objects) {
  if (objects.length === 0) return new Map();

  const result = spawnSync(
    "git",
    ["--no-replace-objects", "-C", repo, "cat-file", "--batch"],
    {
      input: objects.map(({ object }) => object + "\n").join(""),
      encoding: null,
      maxBuffer: MAX_BUFFER,
      windowsHide: true,
    },
  );
  if (result.error) throw result.error;
  if (result.status !== 0) {
    const detail = utf8.decode(result.stderr ?? new Uint8Array()).trim();
    throw new Error(detail || "git cat-file --batch failed");
  }

  const output = result.stdout;
  const blobs = new Map();
  let offset = 0;

  for (const requested of objects) {
    const headerEnd = output.indexOf(0x0a, offset);
    if (headerEnd < 0) throw new Error("Truncated git cat-file header");
    const header = utf8.decode(output.subarray(offset, headerEnd));
    const match = /^([0-9a-f]{40,64}) blob ([0-9]+)$/u.exec(header);
    if (!match || match[1] !== requested.object) {
      throw new Error("Unexpected git cat-file response: " + header);
    }

    const size = Number(match[2]);
    if (!Number.isSafeInteger(size) || size < 0) {
      throw new Error("Invalid git cat-file blob size: " + match[2]);
    }

    const contentStart = headerEnd + 1;
    const contentEnd = contentStart + size;
    if (contentEnd >= output.length || output[contentEnd] !== 0x0a) {
      throw new Error("Truncated git cat-file blob: " + requested.path);
    }

    // Validate source encoding now, then retain it as text for the AST parser.
    const source = utf8.decode(output.subarray(contentStart, contentEnd));
    blobs.set(requested.object, source);
    offset = contentEnd + 1;
  }

  if (offset !== output.length) {
    throw new Error("Unexpected trailing output from git cat-file --batch");
  }
  return blobs;
}

function member(node) {
  if (ts.isPropertyAccessExpression(node)) return node.name.text;
  if (ts.isElementAccessExpression(node)) {
    return literal(node.argumentExpression);
  }
  return null;
}

function literal(node) {
  return node &&
    (ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node))
    ? node.text
    : null;
}

// These two project wrappers take an actor token before the RPC name.
function rpcNameIndex(file, receiver) {
  if (!ts.isIdentifier(receiver)) return 0;
  if (
    file === "supabase/functions/accounts/handler.ts" &&
    receiver.text === "deps"
  ) {
    return 1;
  }
  if (
    file === "supabase/functions/course-documents/handler.ts" &&
    receiver.text === "dependencies"
  ) {
    return 1;
  }
  return 0;
}

function scan(file, source, candidates, edgeEntrypoints) {
  const ast = ts.createSourceFile(file, source, ts.ScriptTarget.Latest, true);
  const line = (position) =>
    ast.getLineAndCharacterOfPosition(position).line + 1;
  if (ast.parseDiagnostics.length) {
    throw new Error(
      ast.parseDiagnostics
        .map((diagnostic) =>
          [
            file,
            line(diagnostic.start ?? 0),
            ts.flattenDiagnosticMessageText(diagnostic.messageText, "\n"),
          ].join(":"),
        )
        .join("\n"),
    );
  }

  const edge = file.startsWith("supabase/functions/");
  function visit(node) {
    if (ts.isCallExpression(node)) {
      const callee = node.expression;
      const property = member(callee);
      const site = {
        path: file,
        line: line(
          callee.name?.getStart(ast) ??
            callee.argumentExpression?.getStart(ast) ??
            callee.getStart(ast),
        ),
      };
      if (property === "rpc") {
        candidates.push({
          ...site,
          kind: edge ? "edge-rpc" : "browser-rpc",
          name: literal(node.arguments[rpcNameIndex(file, callee.expression)]),
        });
      } else if (
        property === "invoke" &&
        member(callee.expression) === "functions"
      ) {
        candidates.push({
          ...site,
          kind: "edge-invoke",
          name: literal(node.arguments[0]),
        });
      } else if (property === "channel") {
        candidates.push({
          ...site,
          kind: "realtime-channel",
          name: literal(node.arguments[0]),
        });
      } else if (
        edge &&
        property === "serve" &&
        ts.isIdentifier(callee.expression) &&
        callee.expression.text === "Deno"
      ) {
        edgeEntrypoints.push({ ...site, kind: "deno-serve", name: null });
      }
    }
    ts.forEachChild(node, visit);
  }
  visit(ast);
}

// Git emits a NUL-delimited tree. Split the header at its first tab to retain
// literal paths. Invalid UTF-8 path bytes fail closed via the fatal decoder.
function inventory(repo, input) {
  const revision = git(
    repo,
    "rev-parse",
    "--verify",
    "--end-of-options",
    input + "^{commit}",
  ).trim();
  if (!/^[0-9a-f]{40,64}$/u.test(revision)) {
    throw new Error("Git returned an invalid commit ID: " + revision);
  }

  const entries = git(repo, "ls-tree", "-r", "-z", revision, "--", ...ROOTS);
  const files = [];
  for (const entry of entries.split("\0").filter(Boolean)) {
    const tab = entry.indexOf("\t");
    if (tab < 0) throw new Error("Malformed git ls-tree record");

    const file = entry.slice(tab + 1);
    const header = entry.slice(0, tab);
    const match = /^(100644|100755) blob ([0-9a-f]{40,64})$/u.exec(header);
    if (!match || !/\.tsx?$/u.test(file)) continue;

    files.push({ path: file, object: match[2] });
  }

  const uniqueFiles = [
    ...new Map(files.map((file) => [file.object, file])).values(),
  ];
  const blobs = readBlobs(repo, uniqueFiles);
  const candidates = [];
  const edgeEntrypoints = [];
  for (const file of files) {
    scan(file.path, blobs.get(file.object), candidates, edgeEntrypoints);
  }

  return {
    revision,
    scope: {
      roots: ROOTS,
      includesTests: true,
      note: "Syntactic candidates may include unrelated method calls or miss indirect calls. Runtime dependencies, deployment, external consumers and actor visibility require separate evidence. Git paths and source blobs must be valid UTF-8.",
    },
    candidates,
    edgeEntrypoints,
  };
}

try {
  const argv = process.argv.slice(2);
  if (argv.length === 1 && ["--help", "-h"].includes(argv[0])) {
    process.stdout.write(USAGE + "\n");
  } else {
    const values = options(argv);
    const result = inventory(
      values.get("--repo") ?? ".",
      values.get("--revision"),
    );
    process.stdout.write(JSON.stringify(result, null, 2) + "\n");
  }
} catch (error) {
  const detail = error.stderr?.toString("utf8").trim() || error.message;
  process.stderr.write("Source inventory failed: " + detail + "\n");
  process.exitCode = 1;
}
