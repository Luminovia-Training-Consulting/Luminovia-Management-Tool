/** Delivers a bounded batch of committed, company-scoped course events. */
import { createHmac, randomUUID } from "node:crypto";
import { lookup } from "node:dns/promises";
import https from "node:https";
import { isIP } from "node:net";
import { connect as connectTls } from "node:tls";
import { setTimeout as sleep } from "node:timers/promises";
import { pathToFileURL } from "node:url";
import { isAbsolute } from "node:path";
import {
  nativeWebhookRpc,
  publicAddress,
  readWorkerResponse,
} from "./notification-push-worker.mjs";

const deliveriesPerBatch = 10;
const batchesPerPoll = 3;
const destinationName =
  /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}\/[a-z][a-z0-9-]{0,39}$/;

/** Require an exact operator-configured HTTPS destination for each tenant and alias. */
export function webhookConfiguration(env) {
  const flag = env.PORTAL_RUST_WEBHOOK_WORKER ?? "0";
  const storage = env.PORTAL_RUST_STORAGE_ONLY ?? "0";
  if (!["0", "1"].includes(storage) ||
    (storage === "1" && (flag !== "1" || env.PORTAL_WEBHOOK_SERVICE_KEY))) {
    throw new Error("invalid_webhook_configuration");
  }
  if (flag === "1") {
    const nativeKeyFile = env.LUMINOVIA_WEBHOOK_WORKER_KEY_FILE;
    if (typeof nativeKeyFile !== "string" || !isAbsolute(nativeKeyFile) ||
      nativeKeyFile.includes("\0")) {
      throw new Error("invalid_webhook_configuration");
    }
    return {
      nativeKeyFile,
      destinations: webhookDestinations(env.PORTAL_WEBHOOK_DESTINATIONS),
    };
  }
  if (flag !== "0") throw new Error("invalid_webhook_configuration");
  const api = new URL(env.PORTAL_WEBHOOK_API_URL);
  const serviceKey = env.PORTAL_WEBHOOK_SERVICE_KEY;
  if (
    !(
      api.protocol === "https:" ||
      (api.protocol === "http:" &&
        ["127.0.0.1", "[::1]"].includes(api.hostname))
    ) ||
    api.username ||
    api.password ||
    api.search ||
    api.hash ||
    !["/", "/backend", "/backend/"].includes(api.pathname) ||
    !serviceKey ||
    /\s/.test(serviceKey)
  )
    throw new Error("invalid_webhook_configuration");
  return {
    api: api.href.replace(/\/$/, ""),
    serviceKey,
    destinations: webhookDestinations(env.PORTAL_WEBHOOK_DESTINATIONS),
  };
}

/** Keep the operator preflight and the delivery worker on the same allowlist. */
function webhookDestinations(encoded = "{}") {
  if (encoded.length > 65536) throw new Error("invalid_webhook_destinations");
  const destinationMap = JSON.parse(encoded);
  if (
    !destinationMap ||
    typeof destinationMap !== "object" ||
    Array.isArray(destinationMap)
  )
    throw new Error("invalid_webhook_destinations");
  const entries = Object.entries(destinationMap);
  if (entries.length > 100) throw new Error("invalid_webhook_destinations");
  return new Map(
    entries.map(([name, value]) => {
      if (
        !destinationName.test(name) ||
        typeof value !== "string" ||
        value.length > 2048 ||
        /[\s\\]/.test(value)
      )
        throw new Error("invalid_webhook_destination");
      const url = new URL(value);
      if (
        url.protocol !== "https:" ||
        url.port ||
        url.username ||
        url.password ||
        url.hash ||
        url.search ||
        isIP(url.hostname) ||
        !url.hostname.includes(".")
      )
        throw new Error("invalid_webhook_destination");
      return [name, url];
    }),
  );
}

/** Build the exact bytes signed with the per-subscription key. */
export function signedWebhook(event, secret, now = Date.now()) {
  const body = JSON.stringify(event);
  const timestamp = String(Math.floor(now / 1000));
  const signature = createHmac("sha256", Buffer.from(secret, "hex"))
    .update(timestamp + "." + body, "utf8")
    .digest("hex");
  return delivery({ body, event_id: event.id, timestamp, signature: "v1=" + signature });
}

// Never copy arbitrary worker fields into request headers. Native workers
// return only a signed body, never the reusable subscription secret.
function delivery({ body, event_id, timestamp, signature }) {
  if (
    typeof body !== "string" || Buffer.byteLength(body) > 65536 ||
    typeof event_id !== "string" || !/^[0-9a-z_-]{1,128}$/i.test(event_id) ||
    typeof timestamp !== "string" || !/^[0-9]{1,12}$/.test(timestamp) ||
    typeof signature !== "string" || !/^v1=[0-9a-f]{64}$/.test(signature)
  ) throw new Error("webhook_backend_failed");
  return {
    body,
    headers: {
      "Content-Type": "application/json",
      "Content-Length": Buffer.byteLength(body),
      "X-Luminovia-Event-Id": event_id,
      "X-Luminovia-Timestamp": timestamp,
      "X-Luminovia-Signature": signature,
    },
  };
}

/** Direct HTTPS pins the checked DNS answer and never follows redirects. */
function sendWebhook(url, address, { body, headers }) {
  return new Promise((resolve) => {
    const request = https.request(
      url,
      {
        method: "POST",
        headers,
        agent: false,
        signal: AbortSignal.timeout(10000),
        lookup: (_hostname, options, callback) =>
          options.all
            ? callback(null, [address])
            : callback(null, address.address, address.family),
      },
      (response) => {
        const status = response.statusCode ?? 0;
        response.destroy();
        if (status >= 200 && status < 300) resolve("delivered");
        else
          resolve(
            status === 408 || status === 429 || status >= 500
              ? "retry"
              : "failed",
          );
      },
    );
    request.on("error", () => resolve("retry"));
    request.end(body);
  });
}

/** A DNS timeout cannot hold the single worker or its delivery lease. */
async function resolveWebhook(hostname) {
  let timer;
  try {
    return await Promise.race([
      lookup(hostname, { all: true }),
      new Promise((_, reject) => {
        timer = setTimeout(
          () => reject(new Error("webhook_dns_timeout")),
          5000,
        );
      }),
    ]);
  } finally {
    clearTimeout(timer);
  }
}

/** Reject a mixed public and private answer before using any of its addresses. */
async function resolveDestination(url, resolve) {
  let addresses;
  try {
    addresses = await resolve(url.hostname);
  } catch {
    return { status: "dns_unavailable" };
  }
  if (!addresses.length) return { status: "dns_unavailable" };
  if (addresses.some(({ address }) => !publicAddress(address)))
    return { status: "address_denied" };
  return { status: "resolved", address: addresses[0] };
}

/** Check the receiver certificate through the same pinned public address used for delivery. */
function verifyReceiverTls(url, address, connect) {
  return new Promise((resolve) => {
    const socket = connect({
      host: address.address,
      family: address.family,
      port: 443,
      servername: url.hostname,
      rejectUnauthorized: true,
      signal: AbortSignal.timeout(10_000),
    });
    const finish = (verified) => {
      socket.destroy();
      resolve(verified);
    };
    socket.once("secureConnect", () => finish(socket.authorized));
    socket.once("error", () => finish(false));
  });
}

/** Check one configured receiver without creating or consuming a delivery. */
export async function checkWebhookDestination(
  env,
  alias,
  { resolve = resolveWebhook, connect = connectTls } = {},
) {
  const url = webhookDestinations(env.PORTAL_WEBHOOK_DESTINATIONS).get(alias);
  if (!url) return { status: "unknown_destination" };
  const destination = await resolveDestination(url, resolve);
  if (destination.status !== "resolved") return { status: destination.status };
  const verified = await verifyReceiverTls(url, destination.address, connect);
  return { status: verified ? "tls_verified" : "tls_failed" };
}

/** Service credentials are sent only to the configured REST backend. */
async function callBackend(config, action, arguments_) {
  if (config.nativeKeyFile) {
    return nativeWebhookRpc(config, action, arguments_);
  }
  const response = await fetch(config.api + "/rest/v1/rpc/" + action, {
    method: "POST",
    redirect: "error",
    signal: AbortSignal.timeout(10000),
    headers: {
      "content-type": "application/json",
      apikey: config.serviceKey,
      authorization: "Bearer " + config.serviceKey,
    },
    body: JSON.stringify(arguments_),
  });
  return readWorkerResponse(response, "webhook_backend_failed", true);
}

/** Recheck the subscription after DNS resolution, as close to network I/O as possible. */
export async function dispatchCompanyWebhooks(
  config,
  {
    call = callBackend,
    resolve = resolveWebhook,
    send = sendWebhook,
    signal,
    record,
  } = {},
) {
  const names = Array.from(config.destinations.keys());
  if (!names.length) return 0;
  const batch = record ? randomUUID() : undefined;
  let processed = 0;
  function log(event, started, fields) {
    record?.({
      batch,
      ordinal: processed + 1,
      event,
      duration_ms: Math.round(performance.now() - started),
      ...fields,
    });
  }
  async function stage(event, operation, fields) {
    if (!record) return operation();
    const started = performance.now();
    try {
      const value = await operation();
      const metadata = fields(value);
      if (metadata) log(event + "_complete", started, metadata);
      return value;
    } catch (error) {
      log(event + "_failed", started);
      throw error;
    }
  }
  // After shutdown, finish the already leased item and leave the rest queued.
  for (; processed < deliveriesPerBatch && !signal?.aborted; processed++) {
    const lease = await stage(
      "lease",
      () =>
        call(config, "lease_company_course_webhook", { p_destinations: names }),
      (value) => (value ? {} : null),
    );
    if (!lease) break;
    const reference = { p_id: lease.id, p_token: lease.token };
    const url = config.destinations.get(lease.destination);
    let outcome = "cancelled";
    if (url) {
      const destination = await stage(
        "destination",
        () => resolveDestination(url, resolve),
        (value) => ({ status: value.status }),
      );
      if (destination.status === "dns_unavailable") outcome = "retry";
      if (destination.status === "address_denied") outcome = "failed";
      if (destination.status === "resolved") {
        const prepared = await stage(
          "prepare",
          () => call(config, "prepare_company_course_webhook", reference),
          (value) => ({ confirmed: value?.destination === lease.destination }),
        );
        if (prepared?.destination === lease.destination) {
          outcome = await stage(
            "delivery",
            () =>
              send(
                url,
                destination.address,
                config.nativeKeyFile
                  ? delivery(prepared)
                  : signedWebhook(prepared.event, prepared.signing_secret),
              ),
            () => ({}),
          );
        }
      }
    }
    await stage(
      "finish_request",
      () =>
        call(config, "finish_company_course_webhook", {
          ...reference,
          p_result: outcome,
        }),
      () => ({
        outcome: ["delivered", "retry", "failed", "cancelled"].includes(outcome)
          ? outcome
          : "unknown",
      }),
    );
  }
  return processed;
}

/** Drain a bounded backlog sequentially, then wait on idle or failure. */
export async function watchCompanyWebhooks(
  config,
  {
    signal,
    seconds = 60,
    report,
    record,
    dispatch = dispatchCompanyWebhooks,
    wait = sleep,
  },
) {
  if (!Number.isInteger(seconds) || seconds < 15 || seconds > 3600)
    throw new Error("invalid_webhook_poll_interval");
  if (!config.destinations.size)
    throw new Error("webhook_destinations_required");
  while (!signal.aborted) {
    try {
      for (let batch = 0; batch < batchesPerPoll && !signal.aborted; batch++) {
        const processed = await dispatch(config, { signal, record });
        if (processed > 0) report({ status: "processed", processed });
        if (processed < deliveriesPerBatch) break;
      }
    } catch {
      // Each invocation checks the same database lease and retry bound.
      // Provider messages can contain credentials or payload, so report status only.
      report({ status: "failed" });
    }
    if (signal.aborted) break;
    try {
      await wait(seconds * 1000, undefined, { signal });
    } catch (error) {
      if (!signal.aborted) throw error;
    }
  }
}

function recordStage(entry) {
  console.log(
    JSON.stringify({
      timestamp: new Date().toISOString(),
      service: "company-course-webhook-worker",
      ...entry,
    }),
  );
}

/** The private foreground runner is opt-in and stops cleanly under a supervisor. */
async function runCommand(args, env) {
  if (args.length === 2 && args[0] === "--check-destination") {
    const result = await checkWebhookDestination(env, args[1]);
    console.log(JSON.stringify(result));
    if (result.status !== "tls_verified") process.exitCode = 1;
    return;
  }
  if (args.length > 1 || (args.length === 1 && args[0] !== "--watch"))
    throw new Error("invalid_webhook_arguments");
  const rustDelivery = env.PORTAL_RUST_WEBHOOK_DELIVERY ?? "0";
  if (!["0", "1"].includes(rustDelivery))
    throw new Error("invalid_webhook_configuration");
  // The native dispatcher owns delivery when enabled. Leave this legacy
  // process idle so the other JavaScript workers continue to run normally.
  if (rustDelivery === "1") return;
  const config = webhookConfiguration(env);
  if (!args.length) {
    const count = await dispatchCompanyWebhooks(config, {
      record: recordStage,
    });
    console.log("Course webhook deliveries processed:", count);
    return;
  }
  const controller = new AbortController();
  const stop = () => controller.abort();
  process.on("SIGINT", stop);
  process.on("SIGTERM", stop);
  try {
    await watchCompanyWebhooks(config, {
      signal: controller.signal,
      seconds: Number(env.PORTAL_WEBHOOK_POLL_SECONDS ?? 60),
      record: recordStage,
      report: ({ status, processed }) => {
        if (status === "failed")
          console.error("Course webhook dispatch failed. Retrying.");
        else console.log("Course webhook deliveries processed:", processed);
      },
    });
  } finally {
    process.off("SIGINT", stop);
    process.off("SIGTERM", stop);
  }
}

if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(process.argv[1]).href
) {
  try {
    await runCommand(process.argv.slice(2), process.env);
  } catch {
    console.error("Course webhook worker failed.");
    process.exitCode = 1;
  }
}
