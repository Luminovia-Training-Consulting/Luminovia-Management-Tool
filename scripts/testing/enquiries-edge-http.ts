/** Own loopback Node HTTP listener exercising the website enquiry bridge RPC against an isolated test DB. */
import { createHash, timingSafeEqual } from "node:crypto";
import { readFileSync } from "node:fs";
import { createServer, type ServerResponse } from "node:http";

if (process.env.PORTAL_TEST_MODE !== "1") {
  throw Error("Only isolated enquiry HTTP tests");
}
const url = new URL(process.env.SUPABASE_URL ?? "");
const config = readFileSync("supabase/config.toml", "utf8");
const project = /^project_id\s*=\s*"(luminovia-portal-test-[a-f0-9]+)"/m.exec(
  config,
)?.[1];
if (
  !project ||
  project !== process.env.PORTAL_ENQUIRY_TEST_PROJECT ||
  url.origin !== process.env.PORTAL_ENQUIRY_TEST_API_ORIGIN ||
  !["127.0.0.1", "localhost", "[::1]"].includes(url.hostname) ||
  url.username ||
  url.password ||
  url.pathname !== "/" ||
  url.search ||
  url.hash
) {
  throw Error("Only confirmed owned loopback enquiry backend");
}
const candidateOwner = process.env.PORTAL_CANDIDATE_OWNER;
if (candidateOwner) {
  if (
    !/^luminovia-portal-test-[a-f0-9]{24}$/.test(project) ||
    candidateOwner !== project ||
    process.env.PORTAL_DB_CONTAINER !== `supabase_db_${project}` ||
    url.protocol !== "https:" ||
    url.hostname !== "127.0.0.1" ||
    Number(url.port) <= 1024
  ) {
    throw Error("Only confirmed owned native enquiry backend");
  }
} else if (process.env.PORTAL_TEST_RANDOM_SERVICE_PORTS === "1") {
  const api = /\[api\]([\s\S]*?)(?=\n\[|$)/.exec(config)?.[1] ?? "";
  const port = /^port\s*=\s*(\d+)/m.exec(api)?.[1];
  if (
    !/^luminovia-portal-test-[a-f0-9]{8}$/.test(project) ||
    process.env.PORTAL_DB_CONTAINER !== `supabase_db_${project}` ||
    url.protocol !== "http:" ||
    url.hostname !== "127.0.0.1" ||
    !port ||
    url.port !== port
  ) {
    throw Error("Only confirmed owned random-port enquiry backend");
  }
} else if (url.protocol !== "http:" || url.port !== "55321") {
  throw Error("Only canonical loopback enquiry backend");
}

const configuredToken = process.env.PORTAL_WEBSITE_INTEGRATION_TOKEN ?? "";
const serviceKey = process.env.SUPABASE_SERVICE_ROLE_KEY ?? "";
const noticeVersion =
  process.env.PORTAL_WEBSITE_PRIVACY_NOTICE_VERSION ?? "fictional-v1";
const websiteOrigin = process.env.PORTAL_WEBSITE_ORIGIN ?? "";
const enabled = process.env.PORTAL_WEBSITE_ENQUIRIES_ENABLED === "true";

function jsonReply(res: ServerResponse, status: number, body: unknown) {
  res
    .writeHead(status, {
      "Content-Type": "application/json",
      "Cache-Control": "no-store",
    })
    .end(JSON.stringify(body));
}

function tokenMatches(supplied: string, expected: string): boolean {
  if (
    supplied.length < 32 ||
    supplied.length > 256 ||
    expected.length < 32 ||
    expected.length > 256
  ) {
    return false;
  }
  const a = createHash("sha256").update(supplied, "utf8").digest();
  const b = createHash("sha256").update(expected, "utf8").digest();
  return timingSafeEqual(a, b);
}

const uuidRe =
  /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

const server = createServer(async (req, res) => {
  if (req.method !== "POST") {
    return jsonReply(res, 405, { error: "method_not_allowed" });
  }
  const reqPath = (req.url ?? "/").split("?")[0];
  if (
    reqPath !== "/website-enquiries" &&
    reqPath !== "/functions/v1/website-enquiries"
  ) {
    return jsonReply(res, 400, { error: "invalid_request" });
  }
  if (!enabled || !configuredToken || !serviceKey) {
    return jsonReply(res, 503, { error: "integration_unavailable" });
  }
  const origin = req.headers.origin;
  if (typeof origin === "string" && websiteOrigin && origin !== websiteOrigin) {
    return jsonReply(res, 403, { error: "origin_not_allowed" });
  }
  const supplied = req.headers["x-luminovia-integration-token"];
  if (typeof supplied !== "string" || !tokenMatches(supplied, configuredToken)) {
    return jsonReply(res, 401, {
      error: "integration_authentication_required",
    });
  }
  const contentType = req.headers["content-type"] ?? "";
  if (
    !contentType
      .split(";")[0]
      .trim()
      .toLowerCase()
      .startsWith("application/json")
  ) {
    return jsonReply(res, 415, { error: "json_required" });
  }
  const chunks: Buffer[] = [];
  let total = 0;
  for await (const chunk of req) {
    total += (chunk as Buffer).length;
    if (total > 24_000) {
      return jsonReply(res, 413, { error: "invalid_request" });
    }
    chunks.push(chunk as Buffer);
  }
  let payload: Record<string, unknown>;
  try {
    const raw = Buffer.concat(chunks).toString("utf8").replace(/^\ufeff/, "");
    payload = JSON.parse(raw) as Record<string, unknown>;
  } catch {
    return jsonReply(res, 400, { error: "invalid_request" });
  }
  if (
    !payload ||
    typeof payload !== "object" ||
    Array.isArray(payload) ||
    typeof payload.submission_id !== "string" ||
    !uuidRe.test(payload.submission_id) ||
    payload.consent !== true ||
    payload.privacy_notice_version !== noticeVersion
  ) {
    return jsonReply(res, 400, { error: "invalid_request" });
  }

  const sender = createHash("sha256")
    .update(configuredToken, "utf8")
    .digest("hex");
  const { submission_id: p_submission_id, ...rest } = payload;
  const rpcRes = await fetch(`${url.origin}/rest/v1/rpc/receive_website_enquiry`, {
    method: "POST",
    headers: {
      apikey: serviceKey,
      Authorization: `Bearer ${serviceKey}`,
      "Content-Type": "application/json",
    },
    body: JSON.stringify({
      p_sender_hash: sender,
      p_submission_id,
      p_payload: rest,
    }),
  });
  if (!rpcRes.ok) {
    const err = (await rpcRes.json().catch(() => ({}))) as {
      code?: string;
      message?: string;
    };
    if (err.code === "54000") {
      return jsonReply(res, 429, { error: "rate_limited" });
    }
    if (err.message === "Website enquiry retry conflict") {
      return jsonReply(res, 409, { error: "retry_conflict" });
    }
    if (err.code === "22023") {
      return jsonReply(res, 400, { error: "invalid_request" });
    }
    return jsonReply(res, 503, { error: "integration_unavailable" });
  }
  const receiptId = await rpcRes.json().catch(() => null);
  if (typeof receiptId !== "string" || !uuidRe.test(receiptId)) {
    return jsonReply(res, 503, { error: "integration_unavailable" });
  }
  return jsonReply(res, 202, { received: true, receipt: p_submission_id });
});

server.listen(0, "127.0.0.1", () => {
  const address = server.address();
  if (address && typeof address === "object") {
    console.log(`PORTAL_ENQUIRY_TEST_PORT=${address.port}`);
  }
});
