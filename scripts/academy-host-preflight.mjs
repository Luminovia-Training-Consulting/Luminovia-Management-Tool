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
  const failures = [];
  const results = {};
  const check = (name, ok, details = {}) => {
    results[name] = { ok, ...details };
    if (!ok) failures.push(name);
  };
  const finish = () => ({
    version: 1,
    status: failures.length ? "blocked" : "verified",
    checks: results,
    failures,
  });

  const platformSupported = platform === "linux";
  const expectedArchitecture = { x64: "x86_64", arm64: "aarch64" }[
    architecture
  ];
  check("linux", platformSupported);
  check("architecture", Boolean(expectedArchitecture), { architecture });
  if (!platformSupported || !expectedArchitecture) return finish();

  let distribution = null;
  try {
    const os = parseEnv(await readOsRelease());
    if (/^[a-z][a-z0-9_-]*$/.test(os.ID ?? "")) distribution = os.ID;
  } catch {
    // The operator needs a recognizable installation host.
  }
  check("os_distribution", distribution !== null, { id: distribution });
  const paths = isAbsolute(root)
    ? ["", "data", "backups", "browser"].map((name) => join(root, name))
    : [];
  if (
    !isAbsolute(root) ||
    resolve(root) !== root ||
    !paths.every(isPrivateDirectory)
  ) {
    check("private_runtime", false);
    return finish();
  }
  let address;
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
    address = env.ACADEMY_BIND_ADDRESS;
  } catch {
    check("private_runtime", false);
    return finish();
  }
  check("private_runtime", true);

  let pinnedNode = "";
  try {
    pinnedNode = String(await releaseFile()).trim();
  } catch {
    // A missing pin blocks install with the same result as a mismatch.
  }
  check("node_version", nodeVersion === pinnedNode);
  const revision = run("git", ["rev-parse", "--verify", "HEAD"]);
  const trackedChanges = run("git", ["diff", "--quiet", "HEAD", "--"]);
  check(
    "reviewed_checkout",
    revision.status === 0 &&
      revision.stdout.trim() === plan.release.source_revision &&
      trackedChanges.status === 0,
  );
  const python = run("python3", [
    "-c",
    "import sys; sys.exit(sys.version_info < (3, 12))",
  ]);
  check("python_3_12", python.status === 0);
  check("flock", run("flock", ["--version"]).status === 0);
  check("age", run("age", ["--version"]).status === 0);

  const info = readDocker(
    run("docker", [...docker, "info", "--format", "{{json .}}"]),
  );
  check("local_rootful_docker", Boolean(info));
  check(
    "compose_configuration",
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
        "--profile",
        "ingress",
        "--profile",
        "notification-mail",
        "config",
        "--quiet",
      ]).status === 0,
  );
  if (info) {
    check(
      "docker_architecture",
      info.Architecture === expectedArchitecture ||
        info.Architecture === architecture,
    );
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
    const capacity = academyPlan("--academy-capacity", {
      cores: [info.NCPU, cpu()],
      memory: [info.MemTotal, memory()],
      quota: String(plan.licensed_limits.storage_bytes),
      disks,
    });
    for (const name of ["cpu", "ram", "disk"]) {
      const { ok, ...details } = capacity[name];
      check(name, ok === true, details);
    }
  }
  const listeners = run("ss", [
    "-Hln",
    "-t",
    "( sport = :80 or sport = :443 )",
  ]);
  const { bindable, ports, busy } = academyPlan("--academy-ingress", {
    address: address ?? "",
    local: Object.values(localAddresses())
      .flat()
      .map((entry) => entry?.address)
      .filter((value) => typeof value === "string"),
    listeners: listeners.status === 0 ? listeners.stdout : null,
  });
  check("ingress_bind_address", bindable);
  check("ingress_ports", bindable && listeners.status === 0 && !busy.length, {
    ports,
    busy,
  });
  return finish();
}
