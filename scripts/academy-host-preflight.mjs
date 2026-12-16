import { academyMailOverlay } from "./academy-mail-profile.mjs";
/** Read-only host admission for one already verified Academy staging plan. */
import { academyPlan } from "./native-maintenance.mjs";
import { academyTarget } from "./academy-target.mjs";
import { spawnSync } from "node:child_process";
import { readFile } from "node:fs/promises";
import {
  accessSync,
  constants,
  lstatSync,
  statSync,
  realpathSync,
  statfsSync,
} from "node:fs";
import { availableParallelism, networkInterfaces, totalmem } from "node:os";
import { isAbsolute, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseEnv } from "node:util";

const repository = fileURLToPath(new URL("..", import.meta.url));
const docker = ["--host", "unix:///var/run/docker.sock"];

function command(name, args) {
  return spawnSync(name, args, {
    cwd: repository,
    env: {
      PATH: process.env.PATH,
      LANG: "C",
      LC_ALL: "C",
      GIT_OPTIONAL_LOCKS: "0",
    },
    encoding: "utf8",
    timeout: 15_000,
    maxBuffer: 256 * 1024,
  });
}

function privatePath(path) {
  try {
    if (realpathSync(path) !== path) return false;
    const directory = lstatSync(path);
    if (
      !directory.isDirectory() ||
      directory.uid !== process.getuid() ||
      directory.mode & 0o077
    )
      return false;
    accessSync(path, constants.W_OK | constants.X_OK);
    return true;
  } catch {
    return false;
  }
}

function filesystem(path) {
  const info = statSync(path, { bigint: true });
  const storage = statfsSync(path, { bigint: true });
  return { device: info.dev, available: storage.bavail * storage.bsize };
}

/** Read the live kernel listener table. IPv6 wildcard is treated as possibly dual-stack. */
export function busyAcademyIngressPorts(output, address) {
  return academyPlan("--academy-ingress", {
    address,
    local: [],
    listeners: output,
  }).busy;
}

function readDocker(result) {
  if (result.status !== 0) return null;
  try {
    const info = JSON.parse(result.stdout);
    if (
      info.OSType !== "linux" ||
      !Number.isSafeInteger(info.NCPU) ||
      !Number.isSafeInteger(info.MemTotal) ||
      !isAbsolute(info.DockerRootDir ?? "") ||
      !Array.isArray(info.SecurityOptions) ||
      info.SecurityOptions.some((item) => String(item).includes("rootless"))
    )
      return null;
    return info;
  } catch {
    return null;
  }
}

/** A blocked report permits a clean retry after remediation. No command pulls an image or opens a listener. */
export async function checkAcademyHost(
  { root, config, plan, publicConfig, readPrivate },
  {
    run = command,
    platform = process.platform,
    architecture = process.arch,
    nodeVersion = process.versions.node,
    cpu = availableParallelism,
    memory = totalmem,
    localAddresses = networkInterfaces,
    isPrivateDirectory = privatePath,
    disk = filesystem,
    releaseFile = () => readFile(join(repository, ".node-version"), "utf8"),
    readOsRelease = () => readFile("/etc/os-release", "utf8"),
  } = {},
) {
  // Only collect observations here. Keep runtime.env, Docker metadata and
  // private paths out of the report protocol.
  const facts = { platform, architecture, private_runtime: false };
  const finish = () => academyPlan("--academy-host", facts);
  if (platform !== "linux" || !["x64", "arm64"].includes(architecture))
    return finish();

  try {
    facts.distribution = parseEnv(await readOsRelease()).ID ?? null;
  } catch {
    facts.distribution = null;
  }
  const paths = isAbsolute(root)
    ? ["", "data", "backups", "browser"].map((name) => join(root, name))
    : [];
  if (
    !isAbsolute(root) ||
    resolve(root) !== root ||
    !paths.every(isPrivateDirectory)
  ) {
    return finish();
  }
  let address, mailOverlay;
  try {
    const identity = JSON.parse(
      String(await readPrivate(join(root, "installation.json"))),
    );
    const env = parseEnv(String(await readPrivate(join(root, "runtime.env"))));
    academyTarget({
      mode: "host",
      root,
      config,
      identity,
      runtime: env,
      installation_id: plan.release.installation_id,
      edition: plan.release.edition,
      portal_origin: plan.browser.origin,
      publishable: publicConfig.VITE_SUPABASE_PUBLISHABLE_KEY,
    });
    mailOverlay = academyMailOverlay(env, true);
    address = env.ACADEMY_BIND_ADDRESS;
  } catch {
    return finish();
  }
  facts.private_runtime = true;

  let pinnedNode = "";
  try {
    pinnedNode = String(await releaseFile()).trim();
  } catch {
    // A missing pin blocks install with the same result as a mismatch.
  }
  facts.node_version = nodeVersion;
  facts.pinned_node = pinnedNode;
  const revision = run("git", ["rev-parse", "--verify", "HEAD"]);
  const trackedChanges = run("git", ["diff", "--quiet", "HEAD", "--"]);
  facts.revision = revision.status === 0 ? revision.stdout.trim() : null;
  facts.expected_revision = plan.release.source_revision;
  facts.clean = trackedChanges.status === 0;
  const python = run("python3", [
    "-c",
    "import sys; sys.exit(sys.version_info < (3, 12))",
  ]);
  facts.python = python.status === 0;
  facts.flock = run("flock", ["--version"]).status === 0;
  facts.age = run("age", ["--version"]).status === 0;

  const info = readDocker(
    run("docker", [...docker, "info", "--format", "{{json .}}"]),
  );
  facts.docker_arch = info ? String(info.Architecture ?? "") : null;
  facts.compose =
    Boolean(info) &&
    run("docker", [
      ...docker,
      "compose",
      "--env-file",
      join(root, "runtime.env"),
      "-f",
      "deploy/hostinger/selfhost/compose.yml",
      "-f",
      "deploy/academy/compose.override.yml",
      ...mailOverlay,
      "--profile",
      "ingress",
      "--profile",
      "notification-mail",
      "config",
      "--quiet",
    ]).status === 0;
  if (info) {
    let disks;
    try {
      disks = [
        root,
        join(root, "data"),
        join(root, "backups"),
        info.DockerRootDir,
      ].map((path) => {
        const { device, available } = disk(path);
        return [String(device), String(available)];
      });
    } catch {
      disks = null;
    }
    facts.capacity = {
      cores: [info.NCPU, cpu()],
      memory: [info.MemTotal, memory()],
      quota: String(plan.licensed_limits.storage_bytes),
      disks,
    };
  }
  const listeners = run("ss", [
    "-Hln",
    "-t",
    "( sport = :80 or sport = :443 )",
  ]);
  facts.ingress = {
    address: address ?? "",
    local: Object.values(localAddresses())
      .flat()
      .map((entry) => entry?.address)
      .filter((value) => typeof value === "string"),
    listeners: listeners.status === 0 ? listeners.stdout : null,
  };
  return finish();
}
