/** Checks the webhook receiver verifier and the Rust luminovia-webhook worker contract. */
import assert from "node:assert/strict";
import { createHmac } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import test from "node:test";
import { verifyCompanyCourseWebhook } from "./examples/verify-company-course-webhook.mjs";

const signingSecret = "ab".repeat(32);
const event = {
  id: "11111111-2222-3333-4444-555555555555",
  type: "course.schedule_changed",
  version: 1,
  occurred_at: "2026-11-21T10:00:00+00:00",
  course_id: "55555555-4444-3333-2222-111111111111",
};

function signedWebhook(payload, secret, now = Date.now()) {
  const timestamp = String(Math.floor(now / 1000));
  const body = JSON.stringify(payload);
  const signature = createHmac("sha256", Buffer.from(secret, "hex"))
    .update(timestamp + ".", "utf8")
    .update(body, "utf8")
    .digest("hex");
  return {
    body,
    headers: {
      "Content-Type": "application/json",
      "X-Luminovia-Event-Id": payload.id,
      "X-Luminovia-Timestamp": timestamp,
      "X-Luminovia-Signature": `v1=${signature}`,
    },
  };
}

test("receiver verification uses raw bytes, the current timestamp and the matching event ID", () => {
  const now = 1795256000000;
  const { headers, body } = signedWebhook(event, signingSecret, now);
  const normalized = Object.fromEntries(
    Object.entries(headers).map(([name, value]) => [name.toLowerCase(), value]),
  );
  const input = {
    body: Buffer.from(body),
    headers: normalized,
    secret: signingSecret,
    now,
  };
  assert.deepEqual(verifyCompanyCourseWebhook(input), event);
  assert.equal(
    verifyCompanyCourseWebhook({ ...input, body: Buffer.from(body + " ") }),
    null,
  );
  assert.equal(
    verifyCompanyCourseWebhook({ ...input, now: now + 300001 }),
    null,
  );
  assert.equal(
    verifyCompanyCourseWebhook({
      ...input,
      headers: { ...normalized, "x-luminovia-event-id": event.course_id },
    }),
    null,
  );
  assert.equal(
    verifyCompanyCourseWebhook({ ...input, secret: "a".repeat(64) }),
    null,
  );
});

test("Rust luminovia-webhook worker replaces the retired JS worker and keeps strict transport and queue contracts", () => {
  assert.equal(
    existsSync(new URL("./company-course-webhook-worker.mjs", import.meta.url)),
    false,
  );
  const binSource = readFileSync(
    new URL("../backend/src/bin/luminovia-webhook.rs", import.meta.url),
    "utf8",
  );
  const networkSource = readFileSync(
    new URL("../backend/src/bin/webhook/network.rs", import.meta.url),
    "utf8",
  );
  const queueSource = readFileSync(
    new URL("../backend/src/company_webhook_queue.rs", import.meta.url),
    "utf8",
  );
  const roundSource = readFileSync(
    new URL("../backend/src/company_webhook_round.rs", import.meta.url),
    "utf8",
  );

  assert.match(binSource, /--check-destination/);
  assert.match(binSource, /--watch/);
  assert.match(binSource, /--run/);
  assert.match(binSource, /PORTAL_WEBHOOK_DESTINATIONS/);
  assert.match(binSource, /for _ in 0\.\.3/);
  assert.match(networkSource, /url\.scheme\(\) != "https"/);
  assert.match(networkSource, /"tls_verified"/);
  assert.match(networkSource, /"unknown_destination"/);
  assert.match(queueSource, /lease_company_course_webhook/);
  assert.match(roundSource, /MAX_BATCH:\s*usize\s*=\s*10/);
});
