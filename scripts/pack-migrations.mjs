/** Build one portable archive without rewriting the migration ledger. */
import { createHash, randomUUID } from "node:crypto";
import { mkdir, rename, rm, writeFile } from "node:fs/promises";
import { resolve } from "node:path";
import { readMigrationFiles } from "./migration-source-inventory.mjs";
import { pathToFileURL } from "node:url";
import {
  Uint8ArrayReader,
  Uint8ArrayWriter,
  ZipReader,
  ZipWriter,
} from "@zip.js/zip.js";

const digest = (data) => createHash("sha256").update(data).digest("hex");

/** Hash the same bytes and names that the installer will receive. */
export async function packMigrations(directory) {
  const sources = await readMigrationFiles(directory);
  const files = [...sources.keys()];
  if (!files.length) throw new Error("Empty migration history");
  const writer = new ZipWriter(new Uint8ArrayWriter(), {
    useWebWorkers: false,
    lastModDate: new Date(2000, 0, 1),
    extendedTimestamp: false,
  });
  const inventory = [];
  for (const [file, source] of sources) {
    const version = file.slice(0, 14);
    inventory.push({ version, sha256: digest(source) });
    await writer.add(
      "supabase/migrations/" + file,
      new Uint8ArrayReader(source),
    );
  }
  const bytes = await writer.close();
  // Check every decompressed entry before publishing the archive.
  const reader = new ZipReader(new Uint8ArrayReader(bytes), {
    useWebWorkers: false,
  });
  try {
    const entries = await reader.getEntries();
    if (entries.length !== files.length)
      throw new Error("Incomplete migration archive");
    for (const [index, entry] of entries.entries()) {
      if (
        entry.filename !== "supabase/migrations/" + files[index] ||
        digest(
          await entry.getData(new Uint8ArrayWriter(), { checkSignature: true }),
        ) !== inventory[index].sha256
      ) {
        throw new Error("Migration archive verification failed");
      }
    }
  } finally {
    await reader.close();
  }
  return {
    bytes,
    fingerprint: digest(JSON.stringify(inventory)),
    count: files.length,
  };
}

if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(process.argv[1]).href
) {
  const { bytes, fingerprint, count } = await packMigrations(
    resolve("supabase/migrations"),
  );
  await mkdir(".local", { recursive: true });
  const output = ".local/migrations-" + fingerprint + ".zip";
  const staging = output + "." + randomUUID();
  try {
    await writeFile(staging, bytes, { flag: "wx", mode: 0o600 });
    await rename(staging, output);
  } finally {
    await rm(staging, { force: true });
  }
  console.log(count, "verified migrations in", output);
}
