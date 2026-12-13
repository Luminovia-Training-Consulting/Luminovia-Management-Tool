/** Recreate the pinned Rust payload from an existing checkout for format parity tests. */
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { gzipSync } from "node:zlib";
import { migrationSources } from "../migration-history.mjs";

export function packedHistory(root) {
  const { archived, loose } = migrationSources(root);
  for (const name of loose) {
    if (name.slice(0, 14) <= "20261213161000") {
      archived.set(name, readFileSync(join(root, "supabase/migrations", name)));
    }
  }
  let header = "luminovia-migrations-v1\nversion\tfilename\tsize\tsha256\n";
  for (const [name, bytes] of archived) {
    const hash = createHash("sha256").update(bytes).digest("hex");
    header += [name.slice(0, 14), name, bytes.length, hash].join("\t") + "\n";
  }
  return gzipSync(
    Buffer.concat([Buffer.from(header + "\n"), ...archived.values()]),
  );
}
