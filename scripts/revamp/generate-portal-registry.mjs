/** Validate the reviewed contract JSON files. Rust embeds them directly and Edge adapters are retired. */
import assert from "node:assert/strict";
import accounts from "../../backend/src/contracts/accounts.json" with { type: "json" };
import portal from "../../backend/src/contracts/portal.json" with { type: "json" };
import {pathToFileURL} from "node:url";

const {
  portalHttpActions,
  portalHttpMethods,
  portalHttpPutTargets,
  portalHttpPutVersions,
} = portal;

assert.ok(accounts && typeof accounts.paths === "object", "Missing accounts contract paths.");
assert.ok(portalHttpMethods && typeof portalHttpMethods === "object", "Missing portalHttpMethods.");
assert.ok(portalHttpPutTargets && typeof portalHttpPutTargets === "object", "Missing portalHttpPutTargets.");
assert.ok(portalHttpPutVersions && typeof portalHttpPutVersions === "object", "Missing portalHttpPutVersions.");
assert.ok(portalHttpActions && typeof portalHttpActions === "object", "Missing portalHttpActions.");

/** Return an empty adapter map now that Edge compatibility targets are retired. */
export function compatibilityContracts() {
  return new Map();
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  compatibilityContracts();
}
