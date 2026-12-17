/** Build scanner input from the deployable Compose and package dependency inventories. */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const manifests = [
  "deploy/hostinger/selfhost/compose.yml",
  "deploy/hostinger/compose.yml",
  "deploy/academy/compose.override.yml",
];

/** Read declared image pins from Compose source rather than inventing mutable tags. */
function composeImages(text) {
  const result = new Map();
  let currentService = null;
  for (const rawLine of text.split("\n")) {
    const line = rawLine.endsWith("\r") ? rawLine.slice(0, -1) : rawLine;
    if (line.startsWith("  ") && !line.startsWith("   ")) {
      const trimmed = line.slice(2).trimEnd();
      if (/^[a-z][a-z0-9-]*:$/.test(trimmed)) {
        currentService = trimmed.slice(0, -1);
        continue;
      }
    }
    if (line.startsWith("    image:")) {
      const trimmed = line.slice("    image:".length).trimStart();
      const end = trimmed.search(/[\s#]/);
      const value = end === -1 ? trimmed : trimmed.slice(0, end);
      const trailing = end === -1 ? "" : trimmed.slice(end);
      if (value && /^\s*$/.test(trailing)) {
        if (
          !currentService ||
          !/^[A-Za-z0-9._/:+-]+@sha256:[a-f0-9]{64}$/.test(value)
        ) {
          throw new Error("Existing image must be immutable.");
        }
        result.set(currentService, value);
      }
    }
  }
  return result;
}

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

/** Convert a locked npm package-lock graph to a standard CycloneDX component list. */
function npmLockComponents(lock) {
  assert(
    lock?.lockfileVersion === 3 &&
      lock.packages &&
      typeof lock.packages === "object",
    "Unsupported npm lockfile format",
  );
  const packages = Object.entries(lock.packages).filter(([path]) =>
    path.includes("node_modules/"),
  );
  assert(packages.length > 0, "Empty npm lockfile");
  return packages.map(([path, details]) => {
    const name = path.slice(path.lastIndexOf("node_modules/") + "node_modules/".length);
    const version = details?.version;
    assert(
      typeof version === "string" &&
        /^\d+\.\d+\.\d+(?:-[a-zA-Z0-9.-]+)?(?:\+[a-zA-Z0-9.-]+)?$/.test(version) &&
        /^sha512-[A-Za-z0-9+/=]+$/.test(details?.integrity ?? ""),
      "Unrecognized npm lock package pin",
    );
    return {
      type: "library",
      name,
      version,
      purl: `pkg:npm/${encodeURIComponent(name).replace("%2F", "/")}@${encodeURIComponent(version)}`,
    };
  });
}

/** Read the reviewed manifest set and deployed H5P npm lock inventory. */
function main() {
  const [inventory, ...paths] = process.argv.slice(2);
  if (inventory === "images") {
    const images = manifests.flatMap((path) =>
      deployedImages(readFileSync(resolve(root, path), "utf8")),
    );
    for (const image of [...new Set(images)].sort()) console.log(image);
  } else if (inventory === "edge-sbom") {
    const lock = JSON.parse(
      readFileSync(
        resolve(root, "deploy/lms-content/h5p/package-lock.json"),
        "utf8",
      ),
    );
    const components = npmLockComponents(lock);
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
