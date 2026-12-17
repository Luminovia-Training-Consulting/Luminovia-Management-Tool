/** Verify the Rust website enquiry listener and HTTP boundary contracts replace the retired Deno Edge Function. */
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { test } from "node:test";

test("retired Deno website-enquiries Edge runtime is replaced by luminovia-website-enquiry", () => {
  for (const retired of [
    "../supabase/functions/website-enquiries/handler.ts",
    "../supabase/functions/website-enquiries/runtime.ts",
    "../deploy/hostinger/maintenance/selfhost-candidate-check.mjs",
    "../node_modules/deno/deno",
  ]) {
    assert.equal(existsSync(new URL(retired, import.meta.url)), false, retired);
  }

  const binSource = readFileSync(
    new URL("../backend/src/bin/luminovia-website-enquiry.rs", import.meta.url),
    "utf8",
  );
  const httpSource = readFileSync(
    new URL("../backend/src/website_enquiry_http.rs", import.meta.url),
    "utf8",
  );
  const listenerSource = readFileSync(
    new URL("../backend/src/website_enquiry_listener.rs", import.meta.url),
    "utf8",
  );
  const workerSource = readFileSync(
    new URL("../backend/src/website_enquiry_worker.rs", import.meta.url),
    "utf8",
  );

  assert.match(binSource, /LUMINOVIA_WEBSITE_ENQUIRY_ENABLED/);
  assert.match(binSource, /LUMINOVIA_WEBSITE_ENQUIRY_TOKEN_FILE/);
  assert.match(binSource, /website_enquiry_listener::serve/);
  assert.match(httpSource, /ROUTE:\s*&str\s*=\s*"\/functions\/v1\/website-enquiries"/);
  assert.match(httpSource, /MAX_BODY_BYTES:\s*usize\s*=\s*24_000/);
  assert.match(httpSource, /x-luminovia-integration-token/);
  assert.match(listenerSource, /receive_website_enquiry_unix/);
  assert.match(workerSource, /b"receive_website_enquiry"/);
});
