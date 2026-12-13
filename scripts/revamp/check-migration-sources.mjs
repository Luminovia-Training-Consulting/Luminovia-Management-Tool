#!/usr/bin/env node
import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";

import {
  archivePath,
  decodeMigrationHistory,
  migrationBlobId,
} from "../migration-history.mjs";

const manifests = [
  "migration-sources.tsv",
  "main-c83799ef-migration-additions.tsv",
  "main-26ee25ff-migration-additions.tsv",
  "main-d6a3422-migration-additions.tsv",
  "main-9e8c8a2-migration-additions.tsv",
  "main-a4580aa5-migration-additions.tsv",
  "main-dc95c03c-migration-additions.tsv",
  "main-d9d0bed6-migration-additions.tsv",
  "main-e3d94c5a-migration-additions.tsv",
  "main-0ce87acd-migration-additions.tsv",
].map((n) => `docs/architecture/revamp/${n}`);
const header = "version\tpath\tgit_blob\tsha256";
function git(args, cwd, input) {
  const result = spawnSync("git", args, {
    cwd,
    input,
    encoding: null,
    maxBuffer: 64 * 1024 * 1024,
    env: {
      ...process.env,
      GIT_NO_REPLACE_OBJECTS: "1",
      GIT_NO_LAZY_FETCH: "1",
    },
  });
  if (result.error || result.status !== 0)
    throw new Error(`git ${args[0]} failed`);
  return result.stdout;
}
function parse(bytes, name) {
  const text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true })
    .decode(bytes)
    .replace(/\r\n/gu, "\n");
  const lines = text.endsWith("\n")
    ? text.slice(0, -1).split("\n")
    : text.split("\n");
  if (lines.shift() !== header) throw new Error(`${name}: invalid header`);
  let prev = "";
  return lines.map((line, i) => {
    const r = line.split("\t");
    if (r.length !== 4) throw new Error(`${name}:${i + 2}: invalid columns`);
    const [version, path, blob, sha] = r;
    const filenameVersion =
      /^supabase\/migrations\/(\d{14})_[a-z0-9_]+\.sql$/u.exec(path)?.[1];
    const datePrefix = /^(\d{4})(\d{2})(\d{2})/u.exec(version);
    const year = Number(datePrefix?.[1]);
    const month = Number(datePrefix?.[2]);
    const day = Number(datePrefix?.[3]);
    const validDate =
      datePrefix &&
      year > 0 &&
      month >= 1 &&
      month <= 12 &&
      day >= 1 &&
      day <= new Date(Date.UTC(year, month, 0)).getUTCDate();
    if (
      !/^\d{14}$/u.test(version) ||
      !validDate ||
      version <= prev ||
      filenameVersion !== version ||
      !/^[0-9a-f]{40,64}$/u.test(blob) ||
      !/^[0-9a-f]{64}$/u.test(sha)
    )
      throw new Error(`${name}:${i + 2}: invalid or unordered row`);
    prev = version;
    return { version, path, blob, sha };
  });
}
function main() {
  let rev = "HEAD";
  if (process.argv.length > 2) {
    if (
      process.argv.length !== 4 ||
      process.argv[2] !== "--revision" ||
      !process.argv[3] ||
      process.argv[3].startsWith("-")
    )
      throw new Error("usage: --revision <commit-ish>");
    rev = process.argv[3];
  }
  const cwd = process.cwd();
  const commit = git(
    ["rev-parse", "--verify", "--end-of-options", `${rev}^{commit}`],
    cwd,
  )
    .toString("ascii")
    .trim();
  const docs = manifests.map((m) => {
    const entry = git(["ls-tree", "-z", commit, "--", m], cwd)
      .toString("utf8")
      .split("\0")
      .filter(Boolean);
    if (entry.length !== 1 || !/^100644 blob [0-9a-f]{40,64}\t/u.test(entry[0]))
      throw new Error(`${m}: not a regular tracked blob`);
    return parse(git(["cat-file", "blob", `${commit}:${m}`], cwd), m);
  });
  const all = docs.flat();
  const versions = new Set();
  const paths = new Set();
  let priorVersion = "";
  for (const r of all) {
    if (versions.has(r.version) || paths.has(r.path))
      throw new Error("duplicate version or path");
    if (r.version <= priorVersion)
      throw new Error("manifest sequence is not globally chronological");
    priorVersion = r.version;
    versions.add(r.version);
    paths.add(r.path);
  }
  const tree = git(
    [
      "ls-tree",
      "-r",
      "-z",
      "--full-tree",
      commit,
      "--",
      "supabase/migrations",
      archivePath,
    ],
    cwd,
  )
    .toString("utf8")
    .split("\0")
    .filter(Boolean);
  const tracked = new Map();
  const archived = new Map();
  for (const e of tree) {
    const i = e.indexOf("\t");
    const meta = e.slice(0, i).split(" ");
    const p = e.slice(i + 1);
    if (p === archivePath && meta[0] === "100644" && meta[1] === "blob") {
      const prefix = decodeMigrationHistory(
        git(["cat-file", "blob", meta[2]], cwd),
      );
      for (const [name, bytes] of prefix) {
        const path = "supabase/migrations/" + name;
        archived.set(path, bytes);
      }
      continue;
    }
    if (
      !/^supabase\/migrations\/\d{14}_[a-z0-9_]+\.sql$/u.test(p) ||
      meta[1] !== "blob" ||
      !["100644", "100755"].includes(meta[0])
    )
      throw new Error(`unexpected migration tree entry: ${p}`);
    tracked.set(p, meta[2]);
  }
  for (const [path, bytes] of archived) {
    if (tracked.has(path)) throw new Error("duplicate archived migration");
    tracked.set(path, migrationBlobId(bytes));
  }
  const expected = [...tracked].sort(([a], [b]) =>
    a < b ? -1 : a > b ? 1 : 0,
  );
  if (
    all.length !== expected.length ||
    all.some((r, i) => r.path !== expected[i][0] || r.blob !== expected[i][1])
  )
    throw new Error("manifest union membership/blob mismatch");
  // A shallow clone may have no individual objects for the packed prefix.
  const loose = all.slice(archived.size);
  for (const r of all.slice(0, archived.size)) {
    const bytes = archived.get(r.path);
    if (!bytes || createHash("sha256").update(bytes).digest("hex") !== r.sha)
      throw new Error(`archived source digest mismatch: ${r.path}`);
  }
  const raw = git(
    ["cat-file", "--batch"],
    cwd,
    loose.map((r) => `${r.blob}\n`).join(""),
  );
  let at = 0;
  for (const r of loose) {
    const nl = raw.indexOf(10, at);
    if (nl < 0) throw new Error("truncated blob batch");
    const [oid, type, len] = raw.subarray(at, nl).toString("ascii").split(" ");
    const size = Number(len);
    at = nl + 1;
    if (
      oid !== r.blob ||
      type !== "blob" ||
      !Number.isSafeInteger(size) ||
      size < 0 ||
      at + size >= raw.length
    )
      throw new Error("invalid blob batch");
    const b = raw.subarray(at, at + size);
    at += size + 1;
    if (
      raw[at - 1] !== 10 ||
      createHash("sha256").update(b).digest("hex") !== r.sha
    )
      throw new Error(`source digest mismatch: ${r.path}`);
  }
  if (at !== raw.length) throw new Error("trailing blob batch output");
  process.stdout.write(
    `${JSON.stringify({ format_version: 1, revision: commit, scope: "migration manifests and tracked SQL source blobs", manifest_count: manifests.length, migration_count: all.length, verified: true })}\n`,
  );
}
try {
  main();
} catch (e) {
  process.stderr.write(
    `${JSON.stringify({ verified: false, error: e.message })}\n`,
  );
  process.exitCode = 1;
}
