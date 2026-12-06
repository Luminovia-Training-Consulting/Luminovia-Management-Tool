/** Scan exact source and newly pushed commits. Show only location and rule IDs. */
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  lstatSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const sha = /^[a-f0-9]{40}$/;
const root = fileURLToPath(new URL("../", import.meta.url));

/** Use Git objects for the inspected source, even if the working tree has changed. */
function git(args, cwd = root) {
  return execFileSync("git", args, {
    cwd,
    encoding: "utf8",
    maxBuffer: 16 * 1024 * 1024,
    stdio: ["ignore", "pipe", "ignore"],
  });
}

/** Bind an exception to the exact reviewed fixture bytes, rather than a path or a line number alone. */
export function secretFixtureKey(file, rule, content, start, end) {
  assert(
    /^[A-Za-z0-9._/-]+$/.test(file) &&
      !file.startsWith("/") &&
      file.split("/").every((part) => part && part !== "." && part !== ".."),
    "Unexpected scan finding path",
  );
  assert(/^[a-zA-Z0-9._-]+$/.test(rule), "Unexpected scan rule identifier");
  const lines = content.split("\n");
  assert(
    Number.isSafeInteger(start) &&
      Number.isSafeInteger(end) &&
      start >= 1 &&
      start <= end &&
      end <= lines.length,
    "Unexpected source span for a scan finding",
  );
  const lineSha256 = createHash("sha256")
    .update(lines.slice(start - 1, end).join("\n"))
    .digest("hex");
  return `${file}:${rule}:${lineSha256}`;
}

/** Treat unreviewed content or a scanner execution error as a failing check. */
function findings(scanner, args, cwd, directory, trust, snapshot) {
  const report = join(directory, "findings.json");
  const run = spawnSync(
    scanner,
    [
      ...args,
      "--no-banner",
      `--config=${join(directory, "gitleaks.toml")}`,
      "--redact=100",
      "--report-format=json",
      `--report-path=${report}`,
      `--gitleaks-ignore-path=${join(directory, "empty-ignore")}`,
      "--ignore-gitleaks-allow",
      "--exit-code=23",
    ],
    { cwd, stdio: ["ignore", "ignore", "ignore"] },
  );
  assert(
    run.status === 0 || run.status === 23,
    "Secret scanner did not finish",
  );
  const rows = JSON.parse(readFileSync(report, "utf8"));
  rmSync(report);
  assert(Array.isArray(rows), "Invalid secret report");
  const suspect = [];
  for (const row of rows) {
    const file = row.File;
    const commit = snapshot ?? row.Commit;
    assert(sha.test(commit), "Secret finding has no exact commit");
    const content = git(["show", `${commit}:${file}`]);
    const key = secretFixtureKey(
      file,
      row.RuleID,
      content,
      row.StartLine,
      row.EndLine,
    );
    if (!trust.has(key)) {
      suspect.push({
        path: file,
        line: row.StartLine,
        rule: row.RuleID,
        commit,
      });
    }
  }
  assert(
    run.status === 0 || rows.length,
    "Empty report from failing secret scan",
  );
  return suspect;
}

/** Fail closed if a push or pull request cannot be matched to complete local history. */
function compareFrom(event, payload) {
  if (event === "push") return payload.before;
  if (event === "pull_request") return payload.pull_request?.base?.sha;
  assert(
    ["workflow_dispatch", "schedule"].includes(event),
    "Unknown scan event",
  );
  return null;
}

/** Prove attributes did not remove or substitute a file in the source snapshot. */
function verifySnapshot(target, source) {
  const tree = git(["ls-tree", "-r", "-z", target]).split("\0").filter(Boolean);
  assert(tree.length, "Empty tracked source inventory");
  for (const entry of tree) {
    const match = /^(100644|100755) blob ([a-f0-9]{40})\t([\s\S]+)$/.exec(
      entry,
    );
    assert(match, "Unsupported entry in tracked source inventory");
    const [, , expected, file] = match;
    const path = join(source, file);
    assert(lstatSync(path).isFile(), "Tracked source must be a regular file");
    const bytes = readFileSync(path);
    const actual = createHash("sha1")
      .update(`blob ${bytes.length}\0`)
      .update(bytes)
      .digest("hex");
    assert.equal(
      actual,
      expected,
      "Tracked source differs from its Git object",
    );
  }
}

function main() {
  const [scannerPath, localBase, ...extra] = process.argv.slice(2);
  assert(
    scannerPath && !extra.length,
    "Specify the secret scanner and optional base commit",
  );
  const scanner = resolve(scannerPath);
  const target = git(["rev-parse", "HEAD"]).trim();
  let base = localBase ?? null;
  if (
    process.env.GITHUB_ACTIONS === "true" ||
    process.env.GITHUB_SHA !== undefined
  ) {
    assert(
      target === process.env.GITHUB_SHA,
      "Secret scan requires the exact GitHub checkout",
    );
    const event = process.env.GITHUB_EVENT_NAME;
    if (localBase) {
      assert(
        event === "workflow_dispatch",
        "Only a manual workflow run can provide a base commit",
      );
    } else {
      const payload = JSON.parse(
        readFileSync(process.env.GITHUB_EVENT_PATH, "utf8"),
      );
      base = compareFrom(event, payload);
    }
  }
  assert(base === null || sha.test(base ?? ""), "Invalid security scan base");
  if (localBase) {
    const ancestor = spawnSync(
      "git",
      ["merge-base", "--is-ancestor", localBase, target],
      {
        cwd: root,
        stdio: "ignore",
      },
    );
    assert(
      ancestor.status === 0,
      "The selected base is not an ancestor of the scanned commit",
    );
  }
  const fixtureList = JSON.parse(
    git(["show", `${target}:.github/security/secret-fixtures.json`]),
  );
  const trust = new Set(
    fixtureList.map(
      ({ path, rule, lineSha256 }) => `${path}:${rule}:${lineSha256}`,
    ),
  );
  const directory = mkdtempSync(join(tmpdir(), "portal-secrets-"));
  try {
    writeFileSync(join(directory, "empty-ignore"), "", { mode: 0o600 });
    writeFileSync(
      join(directory, "gitleaks.toml"),
      git(["show", `${target}:.github/security/gitleaks.toml`]),
      { mode: 0o600 },
    );
    const archive = join(directory, "source.tar");
    execFileSync("git", ["archive", "--format=tar", "-o", archive, target], {
      cwd: root,
      stdio: "ignore",
    });
    const source = mkdtempSync(join(directory, "source-"));
    execFileSync("tar", ["-xf", archive, "-C", source], { stdio: "ignore" });
    verifySnapshot(target, source);
    const suspect = findings(
      scanner,
      ["dir", "."],
      source,
      directory,
      trust,
      target,
    );
    if (base !== null) {
      if (base !== "0".repeat(40)) git(["cat-file", "-e", `${base}^{commit}`]);
      const range = base === "0".repeat(40) ? target : `${base}..${target}`;
      suspect.push(
        ...findings(
          scanner,
          ["git", ".", `--log-opts=${range}`],
          root,
          directory,
          trust,
        ),
      );
    }
    for (const location of suspect) console.error(JSON.stringify(location));
    assert(
      !suspect.length,
      "Review the reported secret locations before release",
    );
    console.log(
      base === null
        ? "Secret scan passed for the exact source snapshot."
        : "Secret scan passed for the exact source snapshot and selected commit range.",
    );
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
}

if (
  process.argv[1] &&
  resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  try {
    main();
  } catch (error) {
    console.error(
      error instanceof assert.AssertionError
        ? error.message
        : "Could not complete the exact source secret scan.",
    );
    process.exitCode = 1;
  }
}
