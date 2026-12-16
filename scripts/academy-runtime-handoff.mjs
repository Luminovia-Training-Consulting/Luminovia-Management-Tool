/** Signed, minimal operator handoff for one approved Academy runtime. */
import { createPublicKey, KeyObject, sign } from "node:crypto";
import {
  closeSync,
  constants,
  fstatSync,
  openSync,
  readSync,
  realpathSync,
} from "node:fs";
import { isAbsolute, resolve } from "node:path";
import { decideRegistry } from "./academy-registry-operator.mjs";

const domain = "Luminovia Academy Runtime Handoff v1\n";
// Only public target fields cross the operator boundary. Keep the private
// key and the signing domain in the caller.
function readTarget(wire) {
  if (typeof wire !== "string" || wire.length > 16384)
    throw new Error("academy_runtime_handoff_signature");
  const target = JSON.parse(wire);
  if (
    !target ||
    typeof target !== "object" ||
    Array.isArray(target) ||
    JSON.stringify(target) !== wire
  )
    throw new Error("academy_runtime_handoff_signature");
  return target;
}

export function signAcademyRuntimeHandoff(input, key) {
  if (key.type !== "private" || key.asymmetricKeyType !== "ed25519")
    throw new Error("Use an Ed25519 private key to sign the runtime handoff.");
  const { wire } = decideRegistry("runtime-target", { target: input });
  const target = readTarget(wire);
  if (
    Object.keys(input).length !== Object.keys(target).length ||
    !Object.entries(target).every(
      ([name, value]) => Object.hasOwn(input, name) && input[name] === value,
    )
  )
    throw new Error("academy_runtime_handoff_signature");
  const signature = sign(null, Buffer.from(domain + wire), key).toString(
    "base64url",
  );
  return JSON.stringify({ version: 1, target, signature }) + "\n";
}

/** Attest a checked native release with the trusted Academy licence signer.
 * No signing key is needed on the customer host. */
export function signAcademyRuntimeProfile(profile, key) {
  if (key.type !== "private" || key.asymmetricKeyType !== "ed25519")
    throw new Error("academy_runtime_profile_key");
  const { wire } = decideRegistry("runtime-profile-target", { profile });
  readTarget(wire);
  const bytes = Buffer.from("Luminovia Academy Native Runtime v1\n" + wire);
  const signature = sign(null, bytes, key).toString("base64url");
  return JSON.stringify({ wire, signature }) + "\n";
}

export function verifyAcademyRuntimeHandoff(bytes, trustedKey) {
  const source = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  const key =
    trustedKey instanceof KeyObject ? trustedKey : createPublicKey(trustedKey);

  if (key.type !== "public" || key.asymmetricKeyType !== "ed25519")
    throw new Error("academy_runtime_handoff_signature");
  const result = decideRegistry("runtime", {
    wire: source,
    public_key: key
      .export({ type: "spki", format: "der" })
      .toString("base64url"),
  });
  if (
    typeof result?.sha256 !== "string" ||
    !/^[a-f0-9]{64}$/.test(result.sha256)
  )
    throw new Error("academy_runtime_handoff_signature");
  return { target: readTarget(result.wire), sha256: result.sha256 };
}

/** Validate and read the same bounded operator-file descriptor. */
export function readRuntimeHandoffFile(path, privateFile = true) {
  if (
    !isAbsolute(path) ||
    resolve(path) !== path ||
    realpathSync(path) !== path
  )
    throw new Error("academy_runtime_handoff_path");
  const descriptor = openSync(
    path,
    constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK,
  );
  try {
    const before = fstatSync(descriptor, { bigint: true });
    const user = BigInt(process.getuid());
    if (
      !before.isFile() ||
      before.nlink !== 1n ||
      before.size < 1n ||
      before.size > 16_384n ||
      (privateFile
        ? before.uid !== user || (before.mode & 0o077n) !== 0n
        : (before.uid !== user && before.uid !== 0n) ||
          (before.mode & 0o022n) !== 0n)
    )
      throw new Error("academy_runtime_handoff_file");
    const bytes = Buffer.alloc(Number(before.size));
    let position = 0;
    while (position < bytes.length) {
      const count = readSync(
        descriptor,
        bytes,
        position,
        bytes.length - position,
      );
      if (!count) throw new Error("academy_runtime_handoff_changed");
      position += count;
    }
    const after = fstatSync(descriptor, { bigint: true });
    if (
      after.size !== before.size ||
      after.mtimeNs !== before.mtimeNs ||
      after.ctimeNs !== before.ctimeNs
    )
      throw new Error("academy_runtime_handoff_changed");
    return bytes;
  } finally {
    closeSync(descriptor);
  }
}
