// The portal HTTP facade sends each alias to the authenticated POST handler.
// A GET-only public alias or a commented path cannot satisfy that contract.
import portal from "../../backend/src/contracts/portal.json" with { type: "json" };
const {
  portalHttpActions,
  portalHttpMethods,
  portalHttpPutTargets,
  portalHttpPutVersions,
} = portal;

export function requirePortalRoutes(caddy) {
  const pending = new Set(
    [portalHttpMethods, portalHttpActions, portalHttpPutTargets, portalHttpPutVersions]
      .flatMap((table) => Object.keys(table).map((name) => "/rest/v1/rpc/" + name)),
  );
  let native = false;
  let post = false;
  for (const line of caddy.toString("utf8").split("\n")) {
    const [directive, ...fields] = line.replace(/(^|\s)#.*$/, "").trim().split(/\s+/);
    if (directive.startsWith("@rust") && fields[0] === "{") {
      native = true;
      post = false;
    } else if (directive === "}") {
      native = false;
    } else if (native && directive === "method") {
      post = fields.includes("POST");
    } else if (native && post && directive === "path") {
      for (const field of fields) pending.delete(field);
    }
  }
  if (pending.size) {
    throw new Error("Missing Rust POST handlers for portal API " + [...pending].sort().join(", "));
  }
}
