/** Exercise trust, timeout and evidence boundaries without network or credentials. */
import assert from "node:assert/strict";
import { test } from "node:test";
import { probeCms } from "./cms-uptime.mjs";
import { alertCmsFailure } from "./notify-cms-uptime.mjs";

const origin = "https://cms.luminovia.org";
const authPath = "/backend/auth/v1/.well-known/jwks.json";
const assetPath = "/assets/index-fictional.js";
const appHtml = `<title>Luminovia Portal</title><div id="root"></div><script type="module" crossorigin src="${assetPath}"></script>`;
const jwks = {
  keys: [{ kty: "EC", crv: "P-256", x: "fictional-x", y: "fictional-y" }],
};
const fakeWebhook =
  "https://hooks.slack.com/services/TFICTIONAL/BFIXTURE/FictionalToken123";

/** A successful response for each supported public probe path. */
function fixture(path) {
  if (path === "/")
    return new Response(appHtml, {
      headers: { "content-type": "text/html; charset=utf-8" },
    });
  if (path === authPath) return Response.json(jwks);
  assert.equal(path, assetPath);
  return new Response(null, { headers: { "content-type": "text/javascript" } });
}

test("checks the app shell, built module and actual Auth gateway without credentials", async () => {
  const requests = [];
  const result = await probeCms(origin, {
    request: async (target, options) => {
      assert.equal(target.origin, origin);
      assert.equal(options.redirect, "manual");
      assert.equal(options.signal.aborted, false);
      assert.equal(options.headers.Authorization, undefined);
      assert.equal(options.headers.apikey, undefined);
      assert.equal(options.headers.Cookie, undefined);
      requests.push([target.pathname, options.method]);
      return fixture(target.pathname);
    },
  });
  assert.equal(result.outcome, "healthy");
  assert.deepEqual(
    result.checks.map(({ name, status }) => [name, status]),
    [
      ["frontend", 200],
      ["frontend_module", 200],
      ["auth_jwks", 200],
    ],
  );
  assert.deepEqual(requests, [
    ["/", "GET"],
    [authPath, "GET"],
    [assetPath, "HEAD"],
  ]);
  assert.doesNotMatch(JSON.stringify(result), /fictional|\/assets/);
});

test("rejects a missing target, untrusted origin and alternate URLs before requesting", async () => {
  for (const target of [
    undefined,
    "http://cms.luminovia.org",
    "https://portal.luminovia.org",
    `${origin}/`,
    `${origin}/?fixture=secret`,
    "https://fixture@cms.luminovia.org",
  ]) {
    const result = await probeCms(target, {
      request: () => assert.fail("unexpected request"),
    });
    assert.deepEqual(result, { outcome: "invalid_configuration", checks: [] });
  }
});

test("reports gateway maintenance, foreign redirects and HTML served at the module path", async () => {
  const result = await probeCms(origin, {
    request: async ({ pathname }) => {
      if (pathname === authPath)
        return new Response("Maintenance details", { status: 503 });
      if (pathname === assetPath)
        return new Response(null, { headers: { "content-type": "text/html" } });
      return fixture(pathname);
    },
  });
  assert.equal(result.outcome, "unhealthy");
  assert.deepEqual(
    result.checks.map(({ outcome }) => outcome),
    ["ok", "unexpected_content", "unexpected_status"],
  );
  const redirected = await probeCms(origin, {
    request: async ({ pathname }, options) => {
      assert.equal(options.redirect, "manual");
      if (pathname === "/")
        return Response.redirect("https://redirect.invalid/fixture-secret");
      return fixture(pathname);
    },
  });
  assert.equal(redirected.outcome, "unhealthy");
  assert.equal(redirected.checks[0].status, 302);
  assert.equal(redirected.checks[1].outcome, "skipped");
  assert.doesNotMatch(
    JSON.stringify([result, redirected]),
    /redirect\.invalid|Maintenance details|fixture-secret/,
  );
});

test("rejects oversized content, external scripts and private or malformed JWKs", async () => {
  for (const html of [
    appHtml + "a".repeat(65_536),
    appHtml.replace(assetPath, "https://wrong.invalid/source.js"),
    appHtml.replace("src=", "data-src="),
  ]) {
    const result = await probeCms(origin, {
      request: async ({ pathname }) =>
        pathname === "/"
          ? new Response(html, { headers: { "content-type": "text/html" } })
          : Response.json({
              keys: [{ ...jwks.keys[0], d: "untrusted-private-value" }],
            }),
    });
    assert.equal(result.outcome, "unhealthy");
    assert.equal(result.checks[0].outcome, "unexpected_content");
    assert.equal(result.checks[1].outcome, "skipped");
    assert.equal(result.checks[2].outcome, "unexpected_content");
    assert.doesNotMatch(
      JSON.stringify(result),
      /untrusted-private-value|wrong\.invalid/,
    );
  }
});

test("distinguishes timeout and network failure while suppressing exception text", async () => {
  const keepAlive = setTimeout(() => {}, 250);
  try {
    const result = await probeCms(origin, {
      timeoutMs: 8,
      request: async ({ pathname }, { signal }) => {
        if (pathname === authPath) throw Error("sensitive fixture error");
        return new Promise((resolve, reject) => {
          signal.addEventListener("abort", () => reject(signal.reason), {
            once: true,
          });
        });
      },
    });
    assert.deepEqual(
      result.checks.map(({ outcome }) => outcome),
      ["timeout", "skipped", "network_error"],
    );
    assert.doesNotMatch(JSON.stringify(result), /sensitive fixture error/);
  } finally {
    clearTimeout(keepAlive);
  }
});

test("only the approved alert provider receives a generic run link", async () => {
  const base = { origin, webhook: fakeWebhook, runId: "12345" };
  const outcome = await alertCmsFailure({
    ...base,
    request: async (target, options) => {
      assert.equal(target, fakeWebhook);
      assert.equal(options.method, "POST");
      assert.equal(options.redirect, "manual");
      const message = JSON.parse(options.body);
      assert.match(
        message.text,
        /github\.com\/Luminovia-Training-Consulting\/Luminovia-Management-Tool\/actions\/runs\/12345$/,
      );
      assert.doesNotMatch(options.body, /FictionalToken123/);
      assert.equal(message.unfurl_links, false);
      return new Response("ok");
    },
  });
  assert.equal(outcome, "provider_accepted");
  for (const invalid of [
    { webhook: "https://wrong.invalid/services/TFIX/BFIX/FictionalToken123" },
    { webhook: `${fakeWebhook}?query=1` },
    { runId: "12345\n" },
    { origin: "https://portal.luminovia.org" },
  ]) {
    assert.equal(
      await alertCmsFailure({
        ...base,
        ...invalid,
        request: () => assert.fail("unexpected alert request"),
      }),
      "invalid_alert_configuration",
    );
  }
  assert.equal(
    await alertCmsFailure({
      ...base,
      request: async () =>
        new Response("raw response must stay private", { status: 429 }),
    }),
    "provider_rejected",
  );
  assert.equal(
    await alertCmsFailure({
      ...base,
      request: async () => {
        throw Error(fakeWebhook);
      },
    }),
    "provider_unreachable",
  );
});
