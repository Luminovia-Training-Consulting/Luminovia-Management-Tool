/** Read-only public ingress checks, intended to run outside the CMS host. */
import { appendFileSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const instance = JSON.parse(
  readFileSync(new URL("../instance.json", import.meta.url), "utf8"),
);
const limit = 64 * 1024;
const modulePath = /^\/assets\/[A-Za-z0-9_-][A-Za-z0-9_.-]{0,150}\.js$/;
const privateJwkParts = ["d", "k", "p", "q", "dp", "dq", "qi", "oth"];

/** Media and gateway checks may reach only the tracked development origin. */
export function approvedCmsOrigin(origin) {
  return (
    instance.environment === "development" &&
    typeof origin === "string" &&
    origin === instance.portalOrigin &&
    origin.startsWith("https://") &&
    URL.canParse(origin) &&
    new URL(origin).origin === origin
  );
}

/** Bound the decompressed bytes, including responses without Content-Length. */
async function readSmallBody(response) {
  const decoder = new TextDecoder();
  const reader = response.body?.getReader();
  if (!reader) return "";
  let size = 0;
  let text = "";
  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) return text + decoder.decode();
      size += value.byteLength;
      if (size > limit) return "";
      text += decoder.decode(value, { stream: true });
    }
  } finally {
    await reader.cancel().catch(() => undefined);
    reader.releaseLock();
  }
}

/** Accept only the built app shell and a same-origin Vite module path. */
async function frontendModule(response) {
  if (
    !/^text\/html(?:\s*;|$)/i.test(response.headers.get("content-type") ?? "")
  )
    return null;
  const html = await readSmallBody(response);
  if (!/<div\s+id=["']root["'][^>]*>/i.test(html)) return null;
  if (!/<title>\s*Luminovia Portal\s*<\/title>/i.test(html)) return null;
  for (const [tag] of html.matchAll(/<script\b[^>]*>/gi)) {
    if (!/\stype\s*=\s*["']module["']/i.test(tag)) continue;
    const path = /\ssrc\s*=\s*["']([^"']+)["']/i.exec(tag)?.[1];
    if (path && modulePath.test(path) && path.trim() === path) return path;
  }
  return null;
}

/** A valid populated public key set proves the Auth service answers via ingress. */
async function publicSigningKeys(response) {
  if (
    !/^application\/(?:json|jwk-set\+json)(?:\s*;|$)/i.test(
      response.headers.get("content-type") ?? "",
    )
  )
    return false;
  const body = await readSmallBody(response);
  try {
    const { keys } = JSON.parse(body) ?? {};
    return (
      Array.isArray(keys) &&
      keys.length > 0 &&
      keys.every((key) => {
        if (!key || privateJwkParts.some((part) => Object.hasOwn(key, part)))
          return false;
        if (key.kty === "EC")
          return (
            typeof key.x === "string" &&
            typeof key.y === "string" &&
            Boolean(key.x && key.y)
          );
        if (key.kty === "RSA")
          return (
            typeof key.n === "string" &&
            typeof key.e === "string" &&
            Boolean(key.n && key.e)
          );
        return key.kty === "OKP" && typeof key.x === "string" && Boolean(key.x);
      })
    );
  } catch {
    return false;
  }
}

/** Return only fixed outcome labels, elapsed time and the HTTP status as evidence. */
async function check(
  origin,
  request,
  name,
  path,
  method,
  accept,
  isExpected,
  timeoutMs,
) {
  const start = performance.now();
  const signal = AbortSignal.timeout(timeoutMs);
  let status = null;
  let value = null;
  let outcome;
  let response;
  try {
    // Never follow redirects. No cookies, API keys or authorization headers are used.
    response = await request(new URL(path, origin), {
      method,
      redirect: "manual",
      signal,
      headers: { Accept: accept, "Cache-Control": "no-cache" },
    });
    status = response.status;
    if (status !== 200) outcome = "unexpected_status";
    else {
      value = await isExpected(response);
      outcome = value ? "ok" : "unexpected_content";
    }
  } catch {
    outcome = signal.aborted ? "timeout" : "network_error";
  } finally {
    if (response?.body && !response.bodyUsed)
      await response.body.cancel().catch(() => undefined);
  }
  return {
    result: {
      name,
      outcome,
      status,
      durationMs: Math.round(performance.now() - start),
    },
    value,
  };
}

/** GET the shell and public Auth metadata in parallel; verify its module by HEAD. */
export async function probeCms(
  origin,
  { request = fetch, timeoutMs = 8000 } = {},
) {
  if (
    !approvedCmsOrigin(origin) ||
    process.env.NODE_TLS_REJECT_UNAUTHORIZED === "0"
  ) {
    return { outcome: "invalid_configuration", checks: [] };
  }
  const [frontend, auth] = await Promise.all([
    check(
      origin,
      request,
      "frontend",
      "/",
      "GET",
      "text/html",
      frontendModule,
      timeoutMs,
    ),
    check(
      origin,
      request,
      "auth_jwks",
      "/backend/auth/v1/.well-known/jwks.json",
      "GET",
      "application/json, application/jwk-set+json",
      publicSigningKeys,
      timeoutMs,
    ),
  ]);
  const module = frontend.value
    ? (
        await check(
          origin,
          request,
          "frontend_module",
          frontend.value,
          "HEAD",
          "*/*",
          ({ headers }) =>
            /^(?:application|text)\/(?:java|ecma)script(?:\s*;|$)/i.test(
              headers.get("content-type") ?? "",
            ),
          timeoutMs,
        )
      ).result
    : {
        name: "frontend_module",
        outcome: "skipped",
        status: null,
        durationMs: 0,
      };
  const checks = [frontend.result, module, auth.result];
  return {
    outcome: checks.every(({ outcome }) => outcome === "ok")
      ? "healthy"
      : "unhealthy",
    checks,
  };
}

/** The GitHub summary excludes response bodies, redirect locations and errors. */
function summary({ outcome, checks }) {
  const rows = checks.map(
    ({ name, outcome, status, durationMs }) =>
      `| ${name} | ${outcome} | ${status ?? "–"} | ${durationMs} |`,
  );
  return [
    "## CMS development uptime",
    "",
    `Result: **${outcome}**`,
    "",
    "| Check | Result | HTTP | Milliseconds |",
    "| --- | --- | ---: | ---: |",
    ...rows,
    "",
  ].join("\n");
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const result = await probeCms(process.env.CMS_UPTIME_ORIGIN);
  console.log(JSON.stringify(result));
  if (process.env.GITHUB_OUTPUT)
    appendFileSync(process.env.GITHUB_OUTPUT, `outcome=${result.outcome}\n`);
  if (process.env.GITHUB_STEP_SUMMARY)
    appendFileSync(process.env.GITHUB_STEP_SUMMARY, summary(result));
  if (result.outcome !== "healthy") process.exitCode = 1;
}
