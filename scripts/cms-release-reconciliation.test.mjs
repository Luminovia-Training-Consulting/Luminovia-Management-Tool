/** Test release retries against a disposable GitHub metadata and asset fixture. */
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

const root = new URL("../", import.meta.url);
const repository = "Luminovia-Training-Consulting/Luminovia-Management-Tool";
const commit = execFileSync("git", ["rev-parse", "HEAD"], { cwd: root, encoding: "utf8" }).trim();
const tag = `cms-dev-${commit}`;
const title = `CMS development ${commit}`;
const marker = `<!-- luminovia-cms-release-v1:${commit} -->`;
const archive = "Fictional package for publication metadata tests";
const hash = (bytes) => createHash("sha256").update(bytes).digest("hex");
const manifest = JSON.stringify({ schemaVersion: 1, repository, branch: "main", commit, archiveSha256: hash(archive) });
const asset = (name, data) => ({ name, state: "uploaded", size: Buffer.byteLength(data), digest: `sha256:${hash(data)}` });
const both = [asset("cms-release.json", manifest), asset("cms-release.tar.gz", archive)];

// Persist the simulated GitHub state between requests. The fake credential
// never contacts GitHub and refuses commands outside this test's surface.
const fakeGh = `#!/usr/bin/env node
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const args = process.argv.slice(2), file = process.env.FAKE_STATE;
const state = JSON.parse(fs.readFileSync(file, 'utf8'));
const sha = process.env.TARGET_SHA, repo = process.env.GH_REPO, tag = 'cms-dev-' + sha;
const route = args.find(arg => arg.startsWith('repos/')) ?? '';
const release = state.releases[0];
function save(event) {
  state.writes.push(event);
  fs.writeFileSync(file, JSON.stringify(state));
}
function field(name) {
  return args.find(arg => arg.startsWith(name + '='))?.slice(name.length + 1);
}
function emit(data) { console.log(JSON.stringify(data)); }
if (route.endsWith('/branches/main')) console.log(state.head ?? sha);
else if (route.includes('/actions/workflows/')) {
  const workflow = route.includes('/ci.yml/') ? 'ci.yml' : 'security.yml';
  emit({ workflow_runs: [{ id: 1, created_at: '2026-12-06T09:00:00Z', head_sha: sha,
    head_branch: 'main', event: 'push', path: '.github/workflows/' + workflow,
    repository: { full_name: repo }, head_repository: { full_name: repo },
    status: 'completed', conclusion: state.ci ?? 'success' }] });
} else if (route.endsWith('/releases?per_page=100')) {
  if (state.inventoryFails) process.exit(8);
  emit([state.releases]);
} else if (route.includes('/git/matching-refs/')) {
  emit(state.tagCommit ? [{ ref: 'refs/tags/' + tag, object: { type: 'commit', sha: state.tagCommit } }] : []);
} else if (route.endsWith('/releases') && args.includes('POST')) {
  if (release) process.exit(9);
  state.releases.push({ id: 77, target_commitish: field('target_commitish'), tag_name: field('tag_name'),
    name: field('name'), body: field('body'), draft: true, prerelease: true, immutable: false, assets: [] });
  save('create');
  emit(state.releases[0]);
} else if (route.endsWith('/releases/77') && args.includes('PATCH')) {
  release.draft = false;
  release.immutable = state.immutableEnabled !== false;
  state.tagCommit = sha;
  save('publish');
  emit(release);
} else if (route.endsWith('/releases/77')) emit(release);
else if (args[0] === 'release' && args[1] === 'upload') {
  if (!release.draft) process.exit(10);
  const name = path.basename(args[3]), bytes = fs.readFileSync(args[3]);
  if (release.assets.some(item => item.name === name)) process.exit(11);
  release.assets.push({ name, state: 'uploaded', size: bytes.length,
    digest: 'sha256:' + crypto.createHash('sha256').update(bytes).digest('hex') });
  save(name);
  if (state.interruptAfter === name) process.exit(12);
} else if (args[0] === 'release' && args[1] === 'download') {
  const directory = args[args.indexOf('--dir') + 1];
  fs.copyFileSync(path.join(process.env.FAKE_DIRECTORY, 'cms-release.json'), path.join(directory, 'cms-release.json'));
} else process.exit(13);
`;

function exercise(context, overrides = {}) {
    const dir = mkdtempSync(join(tmpdir(), "cms-reconcile-"));
    context.after(() => rmSync(dir, { recursive: true, force: true }));
    const stateFile = join(dir, "state.json");
    const gh = join(dir, "gh");
    writeFileSync(gh, fakeGh);
    chmodSync(gh, 0o700);
    writeFileSync(stateFile, JSON.stringify({ releases: [], writes: [], ...overrides }));
    writeFileSync(join(dir, "cms-release.json"), manifest);
    writeFileSync(join(dir, "cms-release.tar.gz"), archive);
    return {
        state: () => JSON.parse(readFileSync(stateFile, "utf8")),
        run: (arg = dir) => spawnSync("bash", ["scripts/reconcile-cms-release.sh", arg], {
            cwd: root, encoding: "utf8", timeout: 15000,
            env: { ...process.env, PATH: `${dir}:${process.env.PATH}`, GH_REPO: repository, TARGET_SHA: commit,
                FAKE_STATE: stateFile, FAKE_DIRECTORY: dir },
        }),
    };
}

function draft(overrides = {}) {
    return { id: 77, target_commitish: commit, tag_name: tag, name: title, body: marker,
        draft: true, prerelease: true, immutable: false, assets: [], ...overrides };
}

test("an upload that committed before losing its receipt can be resumed once", (context) => {
    const fixture = exercise(context, { interruptAfter: "cms-release.json" });
    assert.equal(fixture.run("--check").status, 3);
    assert.equal(fixture.run().status, 12);
    assert.equal(fixture.state().releases[0].draft, true);
    const retry = fixture.run();
    assert.equal(retry.status, 0, retry.stderr);
    assert.deepEqual(fixture.state().writes, ["create", "cms-release.json", "cms-release.tar.gz", "publish"]);
    assert.deepEqual(fixture.state().releases[0].assets, both);
    assert.equal(fixture.run("--check").status, 0);
    assert.equal(fixture.state().writes.length, 4);
});

test("conflicting, foreign and duplicate drafts cannot be changed", async (context) => {
    for (const [label, overrides] of [
        ["foreign draft", { releases: [draft({ body: "operator-owned" })] }],
        ["conflicting uploaded manifest", { releases: [draft({ assets: [asset("cms-release.json", "different")] })] }],
        ["duplicate release tag", { releases: [draft(), draft()] }],
        ["existing Git tag", { releases: [draft({ assets: both })], tagCommit: commit }],
        ["release inventory unavailable", { inventoryFails: true }],
        ["failed exact suite", { ci: "failure" }],
    ]) await context.test(label, (caseContext) => {
        const fixture = exercise(caseContext, overrides);
        assert.notEqual(fixture.run().status, 0);
        assert.deepEqual(fixture.state().writes, []);
    });
});

test("an existing published release must be immutable and tagged to the exact commit", async (context) => {
    for (const [label, release, tagCommit, accepted] of [
        ["valid immutable release", draft({ draft: false, immutable: true, assets: both }), commit, true],
        ["no immutability", draft({ draft: false, assets: both }), commit, false],
        ["incorrect Git tag target", draft({ draft: false, immutable: true, assets: both }), "f".repeat(40), false],
        ["missing archive", draft({ draft: false, immutable: true, assets: [both[0]] }), commit, false],
    ]) await context.test(label, (caseContext) => {
        const fixture = exercise(caseContext, { releases: [release], tagCommit });
        assert.equal(fixture.run("--check").status === 0, accepted);
        assert.deepEqual(fixture.state().writes, []);
    });
});
