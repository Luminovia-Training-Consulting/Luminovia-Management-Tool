/** Test scanner inputs and exact fixture matching with only synthetic values. */
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  denoNpmComponents,
  deployedImages,
  verifyEdgeInventory,
} from "./security-runtime-inventory.mjs";
import { secretFixtureKey } from "./security-source-scan.mjs";

test("source scan fixture exceptions follow exact bytes and path", () => {
  const match = (file, content, start, end = start) =>
    secretFixtureKey(file, "fictional-example", content, start, end);
  const original = match("tests/fixture.ts", "synthetic fixture\n", 1);
  assert.equal(match("tests/fixture.ts", "\nsynthetic fixture\n", 2), original);
  assert.notEqual(match("tests/other.ts", "synthetic fixture\n", 1), original);
  assert.notEqual(match("tests/fixture.ts", "different value\n", 1), original);
  assert.notEqual(
    match("tests/fixture.ts", "synthetic fixture\nnew line\n", 1, 2),
    original,
  );
  assert.throws(() => match("../outside.ts", "fictional", 1), /finding path/);
  assert.throws(() => match("tests/fixture.ts", "fictional", 2), /source span/);
});

test("deployed image scan rejects mutable, omitted and duplicate service pins", () => {
  const image = "test/library:1.0@" + "sha256:" + "a".repeat(64);
  const pinned = `services:\n  web:\n    image: ${image}\n`;
  assert.deepEqual(deployedImages(pinned), [image]);
  assert.throws(
    () => deployedImages("services:\n  web:\n    image: test/library:latest\n"),
    /immutable/,
  );
  assert.throws(
    () => deployedImages(pinned + `    image: ${image}\n`),
    /inventory/,
  );
  assert.throws(
    () => deployedImages(pinned + "  another:\n    build: .\n"),
    /separate scan/,
  );
});

test("Edge package audit includes transitive npm dependencies and refuses unsupported inputs", () => {
  const lock = {
    version: "5",
    specifiers: { "npm:@example/edge@2.3.4": "2.3.4" },
    npm: {
      "@example/edge@2.3.4": {
        integrity: "sha512-AA==",
        dependencies: ["fictional"],
      },
      "fictional@0.1.0": { integrity: "sha512-BB==" },
    },
  };
  assert.deepEqual(
    denoNpmComponents(lock).map(({ purl }) => purl),
    ["pkg:npm/%40example/edge@2.3.4", "pkg:npm/fictional@0.1.0"],
  );
  assert.throws(() => denoNpmComponents({ ...lock, jsr: {} }), /Unsupported/);
  assert.throws(
    () =>
      denoNpmComponents({
        ...lock,
        specifiers: { "npm:@example/edge@^2": "2.3.4" },
      }),
    /exact npm version/,
  );
  assert.throws(
    () => denoNpmComponents({ ...lock, npm: {} }),
    /exact npm version/,
  );
});

test("Edge vulnerability reports prove every locked package was seen", () => {
  const bom = { components: [{ name: "@example/data", version: "1.2.3" }] };
  const full = {
    Results: [
      {
        Class: "lang-pkgs",
        Type: "node-pkg",
        Packages: [{ Name: "@example/data", Version: "1.2.3" }],
      },
    ],
  };
  assert.deepEqual(verifyEdgeInventory(bom, full), []);
  assert.throws(() => verifyEdgeInventory(bom, { Results: [] }), /omits/);
  assert.throws(() => verifyEdgeInventory({ components: [] }, full), /Empty/);
});
