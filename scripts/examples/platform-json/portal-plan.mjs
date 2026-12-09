/** Rehearse or explicitly apply one versioned Internal Portal JSON plan. */
import { randomUUID } from "node:crypto";
import { readFile } from "node:fs/promises";
import { parseArgs } from "node:util";

const usage = `Usage: node scripts/examples/platform-json/portal-plan.mjs --file <plan.json> [--url <API server>] [--request-id <UUID>] [--apply]
       node scripts/examples/platform-json/portal-plan.mjs --list <kind> [--url <API server>] [--query <text>] [--after-id <UUID>] [--limit <1–50>]

Listing searches the current account's visible records and returns their IDs.
The default for a plan runs a rehearsal. Set --apply to write with current permissions.
Set LUMINOVIA_API_BASE_URL or use --url with the server shown in Internal Portal OpenAPI.
Set LUMINOVIA_PUBLISHABLE_KEY and LUMINOVIA_ACCESS_TOKEN in the environment.
For an unchanged retry of an apply, use the same --request-id.
`;

const actions = new Set(["read", "create", "update", "archive", "delete"]);
const uuid = /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i;

function tokenRole(token) {
  if (!/^[\w-]+\.[\w-]+\.[\w-]+$/.test(token)) return undefined;
  try {
    return JSON.parse(Buffer.from(token.split(".")[1], "base64url").toString())
      ?.role;
  } catch {
    return undefined;
  }
}

function rpcEndpoint(value, name) {
  try {
    const url = new URL(value);
    const loopback = ["localhost", "127.0.0.1", "[::1]"].includes(url.hostname);
    if (
      (url.protocol !== "https:" && !(loopback && url.protocol === "http:")) ||
      url.username ||
      url.password ||
      url.search ||
      url.hash ||
      !["/", "/backend", "/backend/"].includes(url.pathname)
    )
      return undefined;
    return new URL(
      `${url.pathname.replace(/\/$/, "")}/rest/v1/rpc/${name}`,
      url.origin,
    );
  } catch {
    return undefined;
  }
}

function validPlan(document, apply) {
  if (
    document?.format !== "luminovia.platform.plan" ||
    document.version !== 1 ||
    !Array.isArray(document.operations) ||
    !document.operations.length ||
    document.operations.length > 25 ||
    !document.operations.every(
      (operation) =>
        typeof operation?.key === "string" &&
        /^[A-Za-z][A-Za-z0-9_-]{0,63}$/.test(operation.key) &&
        typeof operation.kind === "string" &&
        actions.has(operation.action),
    )
  )
    return false;
  const deletion = document.operations.find(
    ({ action }) => action === "delete",
  );
  return (
    !deletion ||
    (document.operations.length === 1 &&
      (!apply ||
        (typeof deletion.revision === "string" &&
          /^[0-9a-f]{64}$/.test(deletion.revision) &&
          deletion.values?.confirmation === "DELETE")))
  );
}

function validTargetPage(result) {
  return (
    Array.isArray(result?.items) &&
    result.items.length <= 50 &&
    result.items.every(
      (item) =>
        typeof item?.id === "string" &&
        uuid.test(item.id) &&
        typeof item.label === "string",
    ) &&
    (result.next_cursor === null ||
      (typeof result.next_cursor === "string" && uuid.test(result.next_cursor)))
  );
}

function validPlanResult(result) {
  return (
    result?.format === "luminovia.platform.result" &&
    result.version === 1 &&
    typeof result.applied === "boolean" &&
    Array.isArray(result.results)
  );
}

async function main() {
  let options;
  try {
    ({ values: options } = parseArgs({
      options: {
        url: { type: "string" },
        file: { type: "string" },
        list: { type: "string" },
        query: { type: "string" },
        "after-id": { type: "string" },
        limit: { type: "string" },
        "request-id": { type: "string" },
        apply: { type: "boolean", default: false },
        help: { type: "boolean" },
      },
    }));
  } catch {
    console.error(usage);
    return 2;
  }
  if (options.help) {
    console.log(usage);
    return 0;
  }
  const listing = options.list !== undefined;
  const hasSearchOptions = [
    options.query,
    options["after-id"],
    options.limit,
  ].some((value) => value !== undefined);
  if (
    (listing &&
      (options.file !== undefined ||
        options.apply ||
        options["request-id"] !== undefined)) ||
    (!listing && (!options.file || hasSearchOptions))
  ) {
    console.error(usage);
    return 2;
  }

  const endpoint = rpcEndpoint(
    options.url ?? process.env.LUMINOVIA_API_BASE_URL,
    listing ? "platform_json_targets" : "platform_json_plan",
  );
  const apiKey = process.env.LUMINOVIA_PUBLISHABLE_KEY ?? "";
  const accessToken = process.env.LUMINOVIA_ACCESS_TOKEN ?? "";
  if (!endpoint) {
    console.error("Use the Internal Portal API server URL from OpenAPI.");
    return 2;
  }
  if (!/^sb_publishable_[\w-]+$/.test(apiKey) && tokenRole(apiKey) !== "anon") {
    console.error("Set LUMINOVIA_PUBLISHABLE_KEY to the public API key.");
    return 2;
  }
  if (tokenRole(accessToken) !== "authenticated") {
    console.error(
      "Set LUMINOVIA_ACCESS_TOKEN to a current human account access token.",
    );
    return 2;
  }

  let payload;
  if (listing) {
    if (
      !/^[a-z][a-z0-9_]{0,79}$/.test(options.list) ||
      [...(options.query ?? "")].length > 120 ||
      (options["after-id"] !== undefined && !uuid.test(options["after-id"])) ||
      (options.limit !== undefined &&
        !/^(?:[1-9]|[1-4][0-9]|50)$/.test(options.limit))
    ) {
      console.error(
        "Choose a resource kind, a query up to 120 characters, a UUID cursor and a limit from 1 to 50.",
      );
      return 2;
    }
    payload = {
      p_kind: options.list,
      p_query: options.query ?? null,
      p_after_id: options["after-id"] ?? null,
      p_limit: options.limit === undefined ? null : Number(options.limit),
    };
  } else {
    const requestId = options["request-id"] ?? randomUUID();
    if (!uuid.test(requestId)) {
      console.error("Use a UUID for --request-id.");
      return 2;
    }

    let document;
    try {
      document = JSON.parse(await readFile(options.file, "utf8"));
    } catch {
      console.error("Use --file with a readable JSON plan.");
      return 2;
    }
    if (!validPlan(document, options.apply)) {
      console.error(
        "Use a version 1 platform plan with one to 25 operations. A deletion must be the only operation. Applying it requires its reviewed fingerprint as revision and a typed DELETE confirmation.",
      );
      return 2;
    }
    payload = {
      p_document: document,
      p_request_id: requestId,
      p_apply: options.apply,
    };
    console.error(`Request ID: ${requestId}`);
  }
  try {
    const response = await fetch(endpoint, {
      method: "POST",
      headers: {
        Authorization: `Bearer ${accessToken}`,
        apikey: apiKey,
        "Content-Type": "application/json",
        Accept: "application/json",
      },
      body: JSON.stringify(payload),
      redirect: "manual",
      signal: AbortSignal.timeout(30_000),
    });
    if (!response.ok) {
      const error = await response.json().catch(() => null);
      const code = error?.code;
      const safeCode =
        typeof code === "string" && /^[A-Z0-9_]{1,16}$/.test(code);
      console.error(`HTTP ${response.status}${safeCode ? ` (${code})` : ""}`);
      return 1;
    }

    const result = await response.json();
    if (!(listing ? validTargetPage(result) : validPlanResult(result))) {
      console.error(
        listing
          ? "The server did not return a valid target page."
          : "The server did not return a version 1 platform result.",
      );
      return 1;
    }
    const output = JSON.stringify(result);
    if (output.includes(accessToken) || output.includes(apiKey)) {
      console.error("The server returned a credential in its response.");
      return 1;
    }
    console.log(output);
    if (!listing && result.applied !== options.apply) {
      console.error("The result did not confirm the requested execution mode.");
      return 1;
    }
    return 0;
  } catch {
    console.error(
      options.apply
        ? "No valid server result was received. For an unchanged apply retry, reuse the request ID above."
        : "No valid server result was received.",
    );
    return 1;
  }
}

process.exitCode = await main();
