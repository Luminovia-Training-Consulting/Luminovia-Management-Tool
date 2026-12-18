/**
 * Package a customer browser build from committed source. Verify its static
 * inventory and optionally sign the exact bytes for offline distribution.
 */
import { deepStrictEqual } from "node:assert";
import { execFileSync, spawnSync } from "node:child_process";
import {
  createHash,
  createPrivateKey,
  createPublicKey,
  KeyObject,
  sign,
} from "node:crypto";
import {
  closeSync,
  constants,
  fstatSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  openSync,
  readdirSync,
  readSync,
  realpathSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { isAbsolute, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { isDeepStrictEqual } from "node:util";
import { decideRegistry } from "./academy-registry-operator.mjs";
import {
  academyOpenApi,
  projectAcademyExplorer,
} from "../src/features/developer-api/academy-contract.ts";
import { academyWorkflowIndex } from "./academy-workflows.ts";
import { extractGitArchive } from "./extract-git-archive.mjs";
import {
  academySbomPath,
  academyNoticesPath,
  writeAcademyBrowserInventory,
} from "./academy-browser-inventory.ts";
import { loadAcademyBrand } from "./academy-brand-config.ts";
import { offlineAcademyOperator } from "./academy-operator-bin.mjs";
import { academyClientPaths } from "./academy-client-assets.mjs";
import { verifyAcademyLicence } from "./academy-licence.mjs";
import { validatePublicConfig } from "./public-config.ts";

const packageName = "academy-browser.zip";
const manifestName = "manifest.json";
const releaseRoot = fileURLToPath(new URL("..", import.meta.url));
const maxFileBytes = 16 * 1024 * 1024;
const maxTotalBytes = 64 * 1024 * 1024;
const maxArchiveBytes = maxTotalBytes + 1024 * 1024;
const maxFiles = 1024;
const maxReleaseInputBytes = 16_384;
const releaseDomain = "Luminovia Academy Browser Release v1\n";
const fixedFiles = new Set([
  "api/openapi.json",
  "brand/academy-logo.png",
  "brand/space-grotesk-OFL.txt",
  "brand/space-grotesk-latin-wght-normal.woff2",
  "icons/apple-touch-icon.png",
  "icons/icon-192.png",
  "icons/icon-512.png",
  "icons/maskable-512.png",
  "index.html",
  "manifest.webmanifest",
  "push-sw.js",
  "sw.js",
]);
const assetPattern =
  /^assets\/[A-Za-z0-9][.A-Za-z0-9_-]{0,118}-[A-Za-z0-9_-]{8}\.(?:js|css)$/;
const workerPattern = /^workbox-[a-f0-9]{8}\.js$/;
const allowedDirectories = new Set(["assets", "api", "brand", "icons"]);
const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");
const utf8 = new TextDecoder("utf-8", { fatal: true });
const text = (value) => utf8.decode(value);

function inventory(files) {
  return [...files.keys()].sort().map((path) => {
    const bytes = files.get(path);
    return { path, sha256: sha256(bytes), bytes: bytes.length };
  });
}

function browserArchive(mode, metadata, contract, records, data) {
  const {
    sourceRevision,
    edition,
    installationId,
    name,
    shortName,
    defaultLanguage,
    themeColor,
  } = metadata;
  const brand = {
    sourceRevision,
    edition,
    installationId,
    name,
    shortName,
    defaultLanguage,
    themeColor,
  };
  const header = Buffer.from(
    JSON.stringify({ brand, contract, files: records }) + "\n",
  );
  const parts = records ? records.map(({ path }) => data.get(path)) : [data];
  if (
    header.length > 8 * 1024 * 1024 ||
    parts.reduce((n, part) => n + part.length, 0) > 65 * 1024 * 1024
  )
    throw new Error("Customer browser archive exceeds its byte budget.");
  const writing = mode === "--browser-pack";
  const result = spawnSync(offlineAcademyOperator(), [mode], {
    input: Buffer.concat([header, ...parts]),
    env: {},
    timeout: 60000,
    maxBuffer: writing ? 65 * 1024 * 1024 : 1024 * 1024,
  });
  if (result.error || result.status !== 0 || !result.stdout?.length) {
    const reason = /^academy_archive_rejected: ([^\r\n]{1,160})\n?$/.exec(
      result.stderr?.toString(),
    );
    throw new Error(
      reason?.[1] ??
        (writing
          ? "Cannot create customer browser archive."
          : "Unexpected entry in customer browser archive."),
    );
  }
  return result.stdout;
}
// Use the typed Rust field order when emitting a new manifest. When
// reading a signed release, always hash the original file bytes instead.
function parseManifest(input, source = JSON.stringify(input)) {
  const { wire } = decideRegistry("browser-manifest", { wire: source });
  const manifest = JSON.parse(wire);
  if (!isDeepStrictEqual(input, manifest))
    throw new Error("Invalid customer browser package metadata.");
  return manifest;
}

function approvedPath(path) {
  return (
    fixedFiles.has(path) ||
    path === "api/workflows.json" ||
    academyClientPaths.includes(path) ||
    path === academySbomPath ||
    path === academyNoticesPath ||
    workerPattern.test(path) ||
    assetPattern.test(path)
  );
}

/** Only regular, single-link files enter the artefact. Path validation happens before opening. */
function readRegular(path, limit) {
  const fd = openSync(
    path,
    constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK,
  );
  try {
    const before = fstatSync(fd, { bigint: true });
    if (
      !before.isFile() ||
      before.nlink !== 1n ||
      before.size < 1n ||
      before.size > BigInt(limit)
    )
      throw new Error("Expected a single bounded regular artefact file.");
    const bytes = Buffer.alloc(Number(before.size) + 1);
    let used = 0;
    while (used < bytes.length) {
      const count = readSync(fd, bytes, used, bytes.length - used);
      if (!count) break;
      used += count;
    }
    const after = fstatSync(fd, { bigint: true });
    if (
      used !== Number(before.size) ||
      after.mtimeNs !== before.mtimeNs ||
      after.ctimeNs !== before.ctimeNs
    )
      throw new Error("An artefact file changed during preflight.");
    return bytes.subarray(0, used);
  } finally {
    closeSync(fd);
  }
}

/** Walk only the reviewed static output structure, failing on any extra copied file. */
function readBrowserOutput(root) {
  const files = new Map();
  let total = 0;
  function collect(directory, prefix) {
    for (const name of readdirSync(directory).sort()) {
      const path = prefix + name;
      const file = join(directory, name);
      const info = lstatSync(file);
      if (info.isDirectory() && !prefix && allowedDirectories.has(name)) {
        collect(file, path + "/");
      } else {
        if (!info.isFile() || !approvedPath(path))
          throw new Error("Unexpected path in customer browser output.");
        const bytes = readRegular(file, maxFileBytes);
        total += bytes.length;
        if (files.size >= maxFiles || total > maxTotalBytes)
          throw new Error("Customer browser output is too large.");
        files.set(path, bytes);
      }
    }
  }
  collect(root, "");
  return files;
}

/** Keep credentials and private route fragments out of the public backend identifier. */
function backendUrl(url) {
  const parsed = new URL(url);
  if (
    parsed.username ||
    parsed.password ||
    parsed.search ||
    parsed.hash ||
    (parsed.protocol !== "https:" &&
      !(
        parsed.protocol === "http:" &&
        ["127.0.0.1", "[::1]", "localhost"].includes(parsed.hostname)
      ))
  )
    throw new Error(
      "The browser API URL must be HTTPS or loopback without credentials, query or fragment.",
    );
  return url.replace(/\/+$/, "");
}

// Build the reference from the local edition, never from archive metadata
// supplied by the packaged OpenAPI document. Rust owns compatibility policy.
function catalogue(brand, release) {
  const api = academyOpenApi(backendUrl(brand.backend), brand);
  const workflows = academyWorkflowIndex(api, projectAcademyExplorer(api));
  return { api, workflows, release, client_format: "academy-clients-v1" };
}

/** Fixed entry order, stored data and normalized ZIP timestamps make stable inputs reproducible. */
export async function writeAcademyBrowserPackage({
  dist,
  output,
  metadata,
  approvedBrandAssets,
}) {
  if (
    !isAbsolute(dist) ||
    !isAbsolute(output) ||
    !lstatSync(dist).isDirectory()
  )
    throw new Error(
      "An owned browser build and a new absolute output directory are required.",
    );
  const files = readBrowserOutput(dist);
  const contract = catalogue(metadata);
  const records = inventory(files);
  const archive = browserArchive(
    "--browser-pack",
    metadata,
    contract,
    records,
    files,
  );
  for (const [path, bytes] of approvedBrandAssets ?? []) {
    if (!files.get(path)?.equals(bytes))
      throw new Error(
        "Build output does not match the reviewed customer asset bytes.",
      );
  }
  const manifest = parseManifest({
    version: 1,
    kind: "customer-academy-browser",
    customerReady: false,
    ...metadata,
    archive: { name: packageName, sha256: sha256(archive) },
    files: records,
  });
  mkdirSync(output, { mode: 0o700 });
  writeFileSync(join(output, packageName), archive, {
    flag: "wx",
    mode: 0o600,
  });
  writeFileSync(
    join(output, manifestName),
    JSON.stringify(manifest, null, 2) + "\n",
    { flag: "wx", mode: 0o600 },
  );
  return manifest;
}

/** Read the exact manifest bytes once so the signature covers the inventory that is validated. */
function readAcademyManifest(directory) {
  if (!isAbsolute(directory) || !lstatSync(directory).isDirectory())
    throw new Error("An absolute package directory is required.");
  deepStrictEqual(
    readdirSync(directory).sort(),
    [packageName, manifestName].sort(),
    "Unexpected files in the package directory.",
  );
  const bytes = readRegular(join(directory, manifestName), maxFileBytes);
  // Preserve duplicate fields for the strict Rust decoder to reject.
  const source = text(bytes);
  return { manifest: parseManifest(JSON.parse(source), source), bytes };
}

/** Verify the archive against the previously read manifest without extracting any file. */
async function verifyAcademyArchive(directory, manifest, release) {
  const archive = readRegular(join(directory, packageName), maxArchiveBytes);
  if (sha256(archive) !== manifest.archive.sha256)
    throw new Error("Customer browser archive checksum does not match.");
  const contract = catalogue(manifest, release);
  const index = JSON.parse(
    text(
      browserArchive("--browser-index", manifest, contract, undefined, archive),
    ),
  );
  if (!Array.isArray(index) || index.length !== manifest.files.length)
    throw new Error("Customer browser inventory does not match.");
  const files = new Map();
  for (const [path, offset, length] of index) {
    if (
      !Number.isSafeInteger(offset) ||
      offset < 0 ||
      !Number.isSafeInteger(length) ||
      length < 1 ||
      length > maxFileBytes ||
      offset + length > archive.length
    )
      throw new Error("Customer archive entry length does not match.");
    files.set(path, archive.subarray(offset, offset + length));
  }
  deepStrictEqual(
    inventory(files),
    manifest.files,
    "Customer browser inventory does not match.",
  );
  return files;
}

/** Verify the package contents against its inventory. This checks integrity against the supplied manifest. */
export async function verifyAcademyBrowserPackage(directory) {
  const { manifest } = readAcademyManifest(directory);
  await verifyAcademyArchive(directory, manifest);
  return manifest;
}

/** Require an explicit Ed25519 signing key or verifier trust anchor from the operator. */
function releaseKey(input, type) {
  const key =
    input instanceof KeyObject
      ? input
      : type === "private"
        ? createPrivateKey(input)
        : createPublicKey(input);
  if (key.type !== type || key.asymmetricKeyType !== "ed25519")
    throw new Error("academy_browser_release_key");
  return key;
}

/** Domain separation prevents a signature for another document type from authorising a release. */
function releaseMessage(manifestBytes, licence) {
  return Buffer.from(
    releaseDomain + sha256(manifestBytes) + "\n" + sha256(licence),
  );
}

/** Sign a fully verified package for the exact active licence without writing keys or altering the archive. */
export async function signAcademyBrowserRelease({
  directory,
  licence,
  licencePublicKey,
  releasePrivateKey,
  now,
}) {
  const { manifest, bytes } = readAcademyManifest(directory);
  const { state } = verifyAcademyLicence(
    licence,
    licencePublicKey,
    {
      installation_id: manifest.installationId,
      edition: manifest.edition,
      release_commit: manifest.sourceRevision,
    },
    now,
  );
  if (state !== "active") throw new Error("academy_browser_release_inactive");
  await verifyAcademyArchive(directory, manifest);
  return sign(
    null,
    releaseMessage(bytes, licence),
    releaseKey(releasePrivateKey, "private"),
  ).toString("base64url");
}

/**
 * Check the release signature and independently selected installation, edition
 * and revision before inspecting the archive. Report licence status separately
 * so historical bytes remain verifiable during grace and after expiry.
 * Installers can request the verified, prefix-relative bytes without reopening
 * the archive. They still decide whether the returned licence state permits use.
 */
export async function verifyAcademyBrowserRelease({
  directory,
  licence,
  licencePublicKey,
  releasePublicKey,
  signature,
  expected,
  now,
  includeFiles = false,
}) {
  const { manifest, bytes } = readAcademyManifest(directory);
  const { state, terms } = verifyAcademyLicence(
    licence,
    licencePublicKey,
    expected,
    now,
  );
  if (
    terms.installation_id !== manifest.installationId ||
    terms.edition !== manifest.edition ||
    terms.release_commit !== manifest.sourceRevision
  )
    throw new Error("academy_browser_release_binding");
  if (typeof signature !== "string" || !/^[A-Za-z0-9_-]{86}$/.test(signature))
    throw new Error("academy_browser_release_signature");
  const publicKey = releaseKey(releasePublicKey, "public");
  const evidence = {
    manifest_sha256: sha256(bytes),
    licence_sha256: sha256(licence),
    signature,
    public_key: publicKey
      .export({ type: "spki", format: "der" })
      .toString("base64url"),
  };
  const proof = decideRegistry("browser-release", evidence);
  if (proof?.verified !== true)
    throw new Error("academy_browser_release_signature");
  const files = await verifyAcademyArchive(directory, manifest, {
    ...evidence,
    manifest: bytes.toString("utf8"),
  });
  return {
    manifest,
    licenceState: state,
    ...(includeFiles === true
      ? { files, limits: terms.limits, firstModule: terms.modules[0] }
      : {}),
  };
}

/** Compile the exact tracked Git checkout in a private source staging directory. */
async function buildAcademyBrowserPackage(output) {
  const {
    PORTAL_ACADEMY_BRAND_FILE: brandFile,
    VITE_SUPABASE_URL: url,
    VITE_SUPABASE_PUBLISHABLE_KEY: key,
    PATH,
  } = process.env;
  if (!isAbsolute(output ?? ""))
    throw new Error(
      "Provide a new absolute customer package output directory.",
    );
  validatePublicConfig(url, key, true);
  const backend = backendUrl(url);
  const git = (...args) =>
    execFileSync("git", args, {
      cwd: releaseRoot,
      encoding: "utf8",
      timeout: 30_000,
    }).trim();
  const sourceRevision = git("rev-parse", "--verify", "HEAD^{commit}");
  if (git("status", "--porcelain"))
    throw new Error(
      "Commit or revert source changes before building a customer archive.",
    );
  const stage = mkdtempSync(join(tmpdir(), "academy-browser-build-"));
  try {
    const source = join(stage, "source");
    const dist = join(stage, "browser");
    const tracePath = join(stage, "browser-module-trace.json");
    mkdirSync(source);
    await extractGitArchive(releaseRoot, sourceRevision, source);
    const { brand, assets } = loadAcademyBrand(
      brandFile,
      join(source, "public"),
    );
    if (brand.edition === "internal")
      throw new Error("Packaging requires an explicit customer edition.");
    const modules = realpathSync(join(releaseRoot, "node_modules"));
    symlinkSync(modules, join(source, "node_modules"), "junction");
    try {
      execFileSync(
        process.execPath,
        [join(modules, "vite/bin/vite.js"), "build", "--outDir", dist],
        {
          cwd: source,
          timeout: 120_000,
          env: {
            PATH,
            NODE_ENV: "production",
            PORTAL_ACADEMY_OPERATOR_BIN: offlineAcademyOperator(),
            PORTAL_ACADEMY_BRAND_FILE: brandFile,
            PORTAL_ACADEMY_DELIVERY_TRACE: tracePath,
            VITE_SUPABASE_URL: backend,
            VITE_SUPABASE_PUBLISHABLE_KEY: key,
          },
          stdio: ["ignore", "pipe", "pipe"],
        },
      );
    } catch {
      throw new Error(
        "Customer browser compilation failed. Run the customer Vite build locally for details.",
      );
    }
    const {
      edition,
      installationId,
      name,
      shortName,
      defaultLanguage,
      themeColor,
    } = brand;
    writeAcademyBrowserInventory({
      dist,
      tracePath,
      modules,
      packageLock: join(source, "package-lock.json"),
      revision: sourceRevision,
      edition,
    });
    return await writeAcademyBrowserPackage({
      dist,
      output,
      approvedBrandAssets: assets,
      metadata: {
        sourceRevision,
        packageLockSha256: sha256(
          readRegular(join(source, "package-lock.json"), maxFileBytes),
        ),
        edition,
        installationId,
        name,
        shortName,
        defaultLanguage,
        themeColor,
        backend,
      },
    });
  } finally {
    rmSync(stage, { recursive: true, force: true });
  }
}

if (
  process.argv[1] &&
  resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  const [action, directory, ...args] = process.argv.slice(2);
  try {
    if (directory && !args.length && ["build", "verify"].includes(action)) {
      const manifest =
        action === "build"
          ? await buildAcademyBrowserPackage(directory)
          : await verifyAcademyBrowserPackage(directory);
      console.log(
        `${action === "build" ? "Built" : "Verified"} static ${manifest.edition} browser artefact from ${manifest.sourceRevision}: ${manifest.archive.sha256}`,
      );
    } else if (directory && action === "sign-release" && args.length === 3) {
      const [licenceFile, licenceKeyFile, releaseKeyFile] = args;
      const signature = await signAcademyBrowserRelease({
        directory,
        licence: text(readRegular(licenceFile, maxReleaseInputBytes)).trim(),
        licencePublicKey: readRegular(licenceKeyFile, maxReleaseInputBytes),
        releasePrivateKey: readRegular(releaseKeyFile, maxReleaseInputBytes),
      });
      process.stdout.write(signature + "\n");
    } else if (directory && action === "verify-release" && args.length === 7) {
      const [
        signatureFile,
        licenceFile,
        licenceKeyFile,
        releaseKeyFile,
        installationId,
        edition,
        releaseCommit,
      ] = args;
      const { manifest, licenceState } = await verifyAcademyBrowserRelease({
        directory,
        signature: text(readRegular(signatureFile, 128)).trim(),
        licence: text(readRegular(licenceFile, maxReleaseInputBytes)).trim(),
        licencePublicKey: readRegular(licenceKeyFile, maxReleaseInputBytes),
        releasePublicKey: readRegular(releaseKeyFile, maxReleaseInputBytes),
        expected: {
          installation_id: installationId,
          edition,
          release_commit: releaseCommit,
        },
      });
      console.log(
        JSON.stringify({
          installationId: manifest.installationId,
          edition: manifest.edition,
          sourceRevision: manifest.sourceRevision,
          archiveSha256: manifest.archive.sha256,
          licenceState,
          customerReady: manifest.customerReady,
        }),
      );
      if (licenceState !== "active") process.exitCode = 2;
    } else {
      throw new Error(
        "Use build, verify, sign-release or verify-release as documented in deploy/academy/README.md.",
      );
    }
  } catch (error) {
    console.error(
      action === "sign-release" || action === "verify-release"
        ? "Academy browser release rejected. Check the documented inputs, trusted keys and licence binding."
        : error instanceof Error && error.name !== "ZodError"
          ? error.message
          : "Invalid customer browser package metadata.",
    );
    process.exitCode = 1;
  }
}
