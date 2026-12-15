import { packedHistory } from "../testing/packed-history.mjs";
import { migrationSources } from "../migration-history.mjs";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import {
  mkdtempSync,
  mkdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { spawnSync } from "node:child_process";

const here = dirname(fileURLToPath(import.meta.url));
const manifest = join(here, "migration-history", "Cargo.toml");
const names = [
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
];
const root = mkdtempSync(join(tmpdir(), "migration-source-check-"));
try {
  const run = (args = []) =>
    spawnSync("cargo", [
      "run", "--quiet", "--locked", "--manifest-path", manifest,
      "--", "check-sources", "--revision", "HEAD", ...args,
    ], {
      cwd: root,
      encoding: "utf8",
    });
  const git = (...args) => {
    const r = spawnSync("git", args, { cwd: root, encoding: "utf8" });
    assert.equal(r.status, 0, r.stderr);
    return r.stdout.trim();
  };
  git("init", "-q");
  git("config", "core.autocrlf", "false");
  git("config", "user.email", "test@example.invalid");
  git("config", "user.name", "Fixture");
  mkdirSync(join(root, "docs/architecture/revamp"), { recursive: true });
  mkdirSync(join(root, "supabase/migrations"), { recursive: true });
  const sql = Buffer.from("select 1;\r\n");
  const p1 = "supabase/migrations/20260101996099_first.sql";
  const p2 = "supabase/migrations/20260102000000_second.sql";
  const p3 = "supabase/migrations/20260103000000_unlisted.sql";
  const invalidDatePath =
    "supabase/migrations/20261301000000_impossible_date.sql";
  writeFileSync(join(root, p1), sql);
  writeFileSync(join(root, p2), "select 2;\n");
  writeFileSync(join(root, p3), "select 3;\n");
  const row = (version, path) =>
    `${version}\t${path}\t${git("hash-object", path)}\t${createHash("sha256")
      .update(readFileSync(join(root, path)))
      .digest("hex")}`;
  const header = "version\tpath\tgit_blob\tsha256\n";
  const good = names.map((_, i) =>
    i === 0
      ? "version\tpath\tgit_blob\tsha256\n" + row("20260101996099", p1)
      : i === 1
        ? "version\tpath\tgit_blob\tsha256\n" +
          row("20260102000000", p2) +
          "\n" +
          row("20260103000000", p3)
        : "version\tpath\tgit_blob\tsha256",
  );
  function commitManifests(text = good) {
    names.forEach((n, i) =>
      writeFileSync(
        join(root, "docs/architecture/revamp", n),
        Array.isArray(text)
          ? (text[i] ?? header)
          : i === 0
            ? text
            : "version\tpath\tgit_blob\tsha256",
      ),
    );
    git("add", ".");
    git("commit", "-qm", "fixture");
  }
  commitManifests();
  let result = run();
  assert.equal(result.status, 0, result.stderr);
  assert.equal(JSON.parse(result.stdout).migration_count, 3);
  const rejects = (label, bad) => {
    commitManifests(bad);
    const outcome = run();
    assert.equal(outcome.status, 1, `${label}: ${outcome.stderr}`);
  };
  rejects(
    "duplicate version row",
    header + row("20260101996099", p1) + "\n" + row("20260101996099", p1),
  );
  rejects("duplicate version across manifests", [
    header + row("20260101996099", p1),
    header + row("20260101996099", p1),
    header,
    header,
  ]);
  rejects("source digest mismatch", [
    header +
      row("20260101996099", p1).replace(
        /\t[0-9a-f]{64}$/u,
        "\t" + "0".repeat(64),
      ),
    header + row("20260102000000", p2) + "\n" + row("20260103000000", p3),
    header,
    header,
  ]);
  rejects("missing tracked source", [
    header + row("20260101996099", p1),
    header +
      "20260102000000\tsupabase/migrations/20260102000000_missing.sql\t" +
      "0".repeat(40) +
      "\t" +
      "0".repeat(64) +
      "\n" +
      row("20260103000000", p3),
    header,
    header,
  ]);
  const unlisted = [
    header + row("20260101996099", p1),
    header + row("20260102000000", p2),
    header,
    header,
  ];
  commitManifests(unlisted);
  result = run();
  assert.equal(result.status, 1, result.stderr);
  assert.match(result.stderr, /manifest union membership\/blob mismatch/u);
  rejects("global chronology violation", [
    header + row("20260102000000", p2),
    header + row("20260101996099", p1) + "\n" + row("20260103000000", p3),
    header,
    header,
  ]);
  writeFileSync(join(root, invalidDatePath), "select 4;\n");
  rejects("impossible calendar date with matching filename", [
    header + row("20260101996099", p1),
    header + row("20260102000000", p2) + "\n" + row("20260103000000", p3),
    header,
    header + row("20261301000000", invalidDatePath),
  ]);

  // Use only the committed compact source. The original SQL blobs are
  // deliberately absent from this independent Git object database.
  const checkout = join(here, "../..");
  const archive = packedHistory(checkout);
  const sqlDir = join(root, "supabase/migrations");
  rmSync(sqlDir, { recursive: true });
  mkdirSync(sqlDir);
  const newer = migrationSources(checkout).loose.filter(
    (name) => name.slice(0, 14) > "20261213161000",
  );
  for (const name of newer) {
    writeFileSync(
      join(sqlDir, name),
      readFileSync(join(checkout, "supabase/migrations", name)),
    );
  }
  const actual = names.map((name) =>
    readFileSync(join(checkout, "docs/architecture/revamp", name), "utf8"),
  );
  const file = join(root, "supabase/migration-history.gz");
  writeFileSync(file, archive);
  commitManifests(actual);
  result = run();
  assert.equal(result.status, 0, result.stderr);
  assert.equal(JSON.parse(result.stdout).migration_count, 784 + newer.length);
  const damaged = [...actual];
  damaged[0] = damaged[0].replace(/[a-f0-9]{64}(?=\r?\n)/u, "0".repeat(64));
  assert.notEqual(damaged[0], actual[0], "fixture must change a digest");
  commitManifests(damaged);
  assert.match(run().stderr, /archived source digest mismatch/u);
  writeFileSync(file, archive.subarray(0, 100));
  commitManifests(actual);
  assert.equal(run().status, 1);
} finally {
  rmSync(root, { recursive: true, force: true });
}
