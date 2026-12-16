import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

const directories = [
  "ACADEMY_MAIL_SOCKET_DIR",
  "ACADEMY_MAIL_CREDENTIAL_DIR",
  "ACADEMY_MAIL_BINARY_DIR",
];
const identities = ["ACADEMY_MAIL_WORKER_UID", "ACADEMY_MAIL_WORKER_GID"];
const overlay = "deploy/academy/compose.native-mail.yml";

// An incomplete profile must never select the legacy mail services.
export function academyMailProfile(env) {
  if (![...directories, ...identities].some((key) => Object.hasOwn(env, key)))
    return undefined;
  const paths = directories.map((key) => env[key]);
  if (
    !paths.every(
      (path) =>
        path?.startsWith("/") &&
        path === path.trim() &&
        !/[\p{Cc}\\$]/u.test(path) &&
        !path.split("/").includes("..") &&
        resolve(path) !== "/",
    ) ||
    !identities.every(
      (key) => /^[1-9]\d*$/.test(env[key]) && Number(env[key]) < 4294967295,
    )
  )
    throw new Error("academy_mail_profile_invalid");
  const [socket, credentials, binaries] = paths.map((path) => resolve(path));
  return { socket, credentials, binaries };
}

export function academyMailOverlay(env, relative = false) {
  if (!academyMailProfile(env)) return [];
  return [
    "-f",
    relative
      ? overlay
      : fileURLToPath(new URL("../" + overlay, import.meta.url)),
  ];
}
