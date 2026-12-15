import { spawnSync } from "node:child_process";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const backend = fileURLToPath(new URL("../backend/", import.meta.url));

// Operators can pin the release binary. Source checkouts use the locked crate.
export function maintenance(args) {
  const binary = process.env.LUMINOVIA_MAINTENANCE_BINARY;
  const options = {
    stdio: ["ignore", "ignore", "pipe"],
    encoding: "utf8",
    maxBuffer: 1024 * 1024,
  };
  if (binary !== undefined) {
    if (!binary.startsWith("/") || resolve(binary) !== binary)
      throw new Error("invalid maintenance binary path");
    return spawnSync(binary, args, options);
  }
  return spawnSync(
    "cargo",
    [
      "run",
      "--quiet",
      "--locked",
      "--manifest-path",
      join(backend, "Cargo.toml"),
      "--features",
      "finance-db",
      "--bin",
      "luminovia-maintenance",
      "--",
      ...args,
    ],
    { ...options, cwd: backend },
  );
}
