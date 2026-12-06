/** Build scanner input from the deployable Compose and Edge dependency inventories. */
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { composeImages } from "../deploy/hostinger/maintenance/daily-updates.mjs";

const root = fileURLToPath(new URL("../", import.meta.url));
const manifests = [
  "deploy/hostinger/selfhost/compose.yml",
  "deploy/hostinger/compose.yml",
  "deploy/academy/compose.override.yml",
];

/** Refuse unparsed or repeated image declarations rather than scanning a partial inventory. */
export function deployedImages(text) {
  const count = [...text.matchAll(/^\s*image\s*:/gm)].length;
  const images = composeImages(text);
  assert(
    count > 0 && images.size === count,
    "Incomplete Compose image inventory",
  );
  assert(
    !/^\s*build\s*:/m.test(text),
    "Locally built image requires a separate scan",
  );
  return [...images.values()];
}

/** Convert the locked Deno npm graph to a standard SBOM that Trivy can audit. */
export function denoNpmComponents(lock) {
  assert(
    lock.version === "5" &&
      lock.npm &&
      Object.keys(lock).every((key) =>
        ["version", "specifiers", "npm"].includes(key),
      ),
    "Unsupported Deno lock format or ecosystem",
  );
  for (const [specifier, version] of Object.entries(lock.specifiers ?? {})) {
    assert(
      specifier.startsWith("npm:") &&
        typeof version === "string" &&
        specifier.endsWith(`@${version}`) &&
        Object.hasOwn(lock.npm, specifier.slice(4)),
      "Deno dependency must have an exact npm version",
    );
  }
  const packages = Object.entries(lock.npm);
  assert(packages.length > 0, "Empty Deno npm lock");
  return packages.map(([id, details]) => {
    const match =
      /^((?:@[a-z0-9._-]+\/)?[a-z0-9._-]+)@(\d+\.\d+\.\d+(?:-[a-zA-Z0-9.-]+)?(?:\+[a-zA-Z0-9.-]+)?)$/.exec(
        id,
      );
    assert(
      match && /^sha512-[A-Za-z0-9+/=]+$/.test(details?.integrity ?? ""),
      "Unrecognized Deno package pin",
    );
    const [, name, version] = match;
    return {
      type: "library",
      name,
      version,
      purl: `pkg:npm/${encodeURIComponent(name).replace("%2F", "/")}@${encodeURIComponent(version)}`,
    };
  });
}

/** A successful scanner process still has to report every package we supplied. */
export function verifyEdgeInventory(bom, report) {
  const expected = new Set(
    bom.components.map(({ name, version }) => `${name}@${version}`),
  );
  const results = report.Results.filter(
    ({ Class, Type }) => Class === "lang-pkgs" && Type === "node-pkg",
  );
  const actual = new Set(
    results.flatMap(({ Packages }) =>
      (Packages ?? []).map(({ Name, Version }) => `${Name}@${Version}`),
    ),
  );
  assert(expected.size > 0, "Empty input SBOM");
  assert.deepEqual(
    actual,
    expected,
    "The vulnerability report omits locked Edge packages",
  );
  return results.flatMap(({ Vulnerabilities }) => Vulnerabilities ?? []);
}

/** Read the reviewed manifest set and discover all tracked deployed Edge locks. */
function main() {
  const [inventory, ...paths] = process.argv.slice(2);
  if (inventory === "images") {
    const images = manifests.flatMap((path) =>
      deployedImages(readFileSync(resolve(root, path), "utf8")),
    );
    for (const image of [...new Set(images)].sort()) console.log(image);
  } else if (inventory === "edge-sbom") {
    const paths = execFileSync(
      "git",
      ["ls-files", "-z", "--", ":(glob)supabase/functions/**/deno.lock"],
      { cwd: root, encoding: "utf8" },
    )
      .split("\0")
      .filter(Boolean);
    assert(paths.length, "No deployed Edge lockfiles were found");
    const components = paths.flatMap((path) =>
      denoNpmComponents(JSON.parse(readFileSync(resolve(root, path), "utf8"))),
    );
    console.log(
      JSON.stringify({
        bomFormat: "CycloneDX",
        specVersion: "1.5",
        version: 1,
        components: [
          ...new Map(components.map((item) => [item.purl, item])).values(),
        ],
      }),
    );
  } else if (inventory === "verify-edge-report" && paths.length === 2) {
    const [bom, report] = paths.map((path) =>
      JSON.parse(readFileSync(path, "utf8")),
    );
    const vulnerabilities = verifyEdgeInventory(bom, report);
    for (const {
      VulnerabilityID,
      Severity,
      PkgName,
      InstalledVersion,
    } of vulnerabilities)
      console.log(
        JSON.stringify({
          VulnerabilityID,
          Severity,
          PkgName,
          InstalledVersion,
        }),
      );
    console.log(
      `Scanned all ${bom.components.length} locked Edge packages. Findings: ${vulnerabilities.length}.`,
    );
  } else {
    throw new Error("Specify images, edge-sbom or verify-edge-report");
  }
}

if (
  process.argv[1] &&
  resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  main();
}
