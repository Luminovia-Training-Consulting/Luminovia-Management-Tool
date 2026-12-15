/** Regenerate the reviewed path lists from the same Rust registry Axum uses.
 * Cargo diagnostics stay on stderr. Only a complete candidate can replace
 * the current file. The renderer also validates the immutable matcher shape.
 */
import { requirePortalRoutes } from "./portal-routes.mjs";
import { execFileSync } from "node:child_process";
import {
  closeSync,
  lstatSync,
  openSync,
  readFileSync,
  renameSync,
  unlinkSync,
  writeFileSync,
} from "node:fs";
import { randomUUID } from "node:crypto";
import { fileURLToPath } from "node:url";

const root = new URL("../../", import.meta.url);
const target = fileURLToPath(new URL("deploy/hostinger/Caddyfile", root));
function readManaged(path) {
  const file = lstatSync(path);
  if (!file.isFile() || file.nlink !== 1 || file.size > 512 * 1024)
    throw new Error("Expected a regular managed file");
  return { file, input: readFileSync(path) };
}
const gateway = readManaged(target);
const { input } = gateway;
const output = execFileSync("cargo", [
  "run", "--locked", "--quiet", "--features", "finance-db,calendar-api",
  "--bin", "luminovia-maintenance", "--", "--render-storage-routes",
], {
  cwd: new URL("backend/", root),
  input,
  stdio: ["pipe", "pipe", "inherit"],
  maxBuffer: 512 * 1024,
});
if (!output.length) throw new Error("Missing native gateway configuration");
requirePortalRoutes(output);
const reference = fileURLToPath(new URL("docs/architecture/revamp/native-api.md", root));
const catalogue = execFileSync("cargo", [
  "run", "--locked", "--quiet", "--features", "finance-db,calendar-api",
  "--bin", "luminovia-maintenance", "--", "--render-storage-reference",
], {
  cwd: new URL("backend/", root),
  stdio: ["ignore", "pipe", "inherit"],
  maxBuffer: 512 * 1024,
});
if (!catalogue.length) throw new Error("Missing native reference");
publish(target, gateway, output);
publish(reference, readManaged(reference), catalogue);
const envoy = new URL("deploy/hostinger/selfhost/envoy/", root);
const native = fileURLToPath(new URL("cds.native.yaml", envoy));
const clusters = execFileSync("cargo", [
  "run", "--locked", "--quiet", "--features", "finance-db,calendar-api",
  "--bin", "luminovia-maintenance", "--", "--render-native-clusters",
], {
  cwd: new URL("backend/", root),
  input: readManaged(fileURLToPath(new URL("cds.yaml", envoy))).input,
  stdio: ["pipe", "pipe", "inherit"],
  maxBuffer: 512 * 1024,
});
if (!clusters.length) throw new Error("Missing native Envoy clusters");
publish(native, readManaged(native), clusters);

function publish(target, { file, input }, output) {
  if (input.equals(output)) return;
  const next = target + "." + randomUUID();
  const fd = openSync(next, "wx", file.mode & 0o777);
  try {
    try {
      writeFileSync(fd, output);
    } finally {
      closeSync(fd);
    }
    const current = lstatSync(target);
    if (
      file.dev !== current.dev ||
      file.ino !== current.ino ||
      file.mode !== current.mode ||
      current.nlink !== 1 ||
      current.size !== input.length ||
      !input.equals(readFileSync(target))
    )
      throw new Error("Managed file changed during generation");
    renameSync(next, target);
  } catch (error) {
    unlinkSync(next);
    throw error;
  }
}
