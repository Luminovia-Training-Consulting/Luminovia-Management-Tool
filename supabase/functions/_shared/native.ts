/** Service calls never accept the worker family, socket or key from HTTP.
 * Once the native path is selected, its error is final. A lost response
 * may mean the transaction has committed and must not trigger a replay. */
import { boundedBytes } from "./bounded-body.ts";

type Failure = {
  code: string;
  message?: string;
  details?: string | null;
  hint?: string | null;
};
type Result<T> = { data: T | null; error: Failure | null };
type Legacy<T> = () => PromiseLike<Result<T>>;
const unavailable = {
  data: null,
  error: { code: "08006", message: "Service unavailable" },
};
const encoder = new TextEncoder();
const decoder = new TextDecoder("utf-8", { fatal: true });
const families = new Set([
  "identity",
  "entry",
  "integration",
  "launch",
  "files",
  "platform",
  "removal",
]);
const valid = (name: string) => /^[a-z_][a-z0-9_]{0,79}$/.test(name);
const field = (family: string) =>
  "PORTAL_RUST_" + family.toUpperCase() + "_WORKER";
// An absent switch keeps older installations on their configured runtime.
// A malformed explicit switch must never route a write through legacy RPCs.
function enabled(key: string) {
  const value = Deno.env.get(key) ?? "0";
  if (value !== "0" && value !== "1") throw new Error("invalid worker flag");
  return value === "1";
}

// Pin policy before binding any HTTP handler. The host runtime maps an
// invalid worker boot to 503. Reject a partial overlay before any Auth,
// Storage or external mail effects, including on account deletion.
export const storageOnly = enabled("PORTAL_RUST_STORAGE_ONLY");
if (storageOnly) {
  const required = [
    "PORTAL_RUST_EDGE_USERS",
    "PORTAL_RUST_FINANCE",
    "PORTAL_RUST_REMOVAL_ACCOUNT",
    ...Array.from(families, field),
  ];
  if (
    Deno.env.get("PORTAL_RUST_SOCKET_LAYOUT") !== "nested" ||
    !required.every(enabled)
  ) throw new Error("incomplete native storage profile");
}

export function nativeEnabled(key: string) {
  const useNative = enabled(key);
  // A switch lost after boot must never enable the legacy callback.
  if (storageOnly && !useNative) throw new Error("native worker required");
  return useNative;
}

export function nativeWorkerEnabled(family: string) {
  return families.has(family) && nativeEnabled(field(family));
}

function readSize(bytes: Uint8Array) {
  return new DataView(bytes.buffer, bytes.byteOffset, 4).getUint32(0);
}
async function read(conn: Deno.Conn, length: number) {
  const data = new Uint8Array(length);
  for (let offset = 0; offset < length;) {
    const count = await conn.read(data.subarray(offset));
    if (!count) throw new Error("worker unavailable");
    offset += count;
  }
  return data;
}
async function send(conn: Deno.Conn, bytes: Uint8Array) {
  for (let offset = 0; offset < bytes.length;) {
    const count = await conn.write(bytes.subarray(offset));
    if (!count) throw new Error("worker unavailable");
    offset += count;
  }
}
function message(
  direction: number,
  family: string,
  challenge: Uint8Array,
  body: Uint8Array,
) {
  const bytes = new Uint8Array(
    1 + family.length + challenge.length + body.length,
  );
  bytes[0] = direction;
  bytes.set(encoder.encode(family), 1);
  bytes.set(challenge, 1 + family.length);
  bytes.set(body, 1 + family.length + challenge.length);
  return bytes;
}
export async function workerRequest<T>(
  family: string,
  name: string,
  json: string,
): Promise<Result<T>> {
  if (!families.has(family) || !valid(name) || !json.startsWith("{")) {
    return unavailable;
  }
  const data = encoder.encode(name + "\0" + json);
  if (data.length > 4 * 1024 * 1024) {
    return { data: null, error: { code: "54000" } };
  }
  let conn: Deno.Conn | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    const path = "/run/luminovia/" + family;
    const layout = Deno.env.get("PORTAL_RUST_SOCKET_LAYOUT") ?? "flat";
    if (layout !== "nested" && (storageOnly || layout !== "flat")) {
      return unavailable;
    }
    const nested = layout === "nested";
    if (family === "removal" && (!nested || ![
      "deletion_preview", "deletion_confirm", "deletion_execution",
    ].includes(name))) return unavailable;
    const raw = await Deno.readFile(
      (nested ? "/run/luminovia/keys/" + family : path) + ".key",
    );
    let key: CryptoKey;
    try {
      if (!/^[a-fA-F0-9]{64}\n?$/.test(decoder.decode(raw))) return unavailable;
      key = await crypto.subtle.importKey(
        "raw",
        raw.subarray(0, 64),
        { name: "HMAC", hash: "SHA-256" },
        false,
        ["sign", "verify"],
      );
    } finally {
      raw.fill(0);
    }
    conn = await Deno.connect({
      transport: "unix",
      path: (nested ? "/run/luminovia/edge/" + family + "/" + family : path) +
        ".sock",
    });
    timer = setTimeout(() => conn?.close(), 13000);
    const challenge = await read(conn, 32);
    const header = new Uint8Array(36);
    new DataView(header.buffer).setUint32(0, data.length);
    const tag = await crypto.subtle.sign(
      "HMAC",
      key,
      message(1, family, challenge, data),
    );
    header.set(new Uint8Array(tag), 4);
    await send(conn, header);
    await send(conn, data);
    const response = await read(conn, 36);
    const size = readSize(response);
    if (!size || size > 8 * 1024 * 1024) return unavailable;
    const body = await read(conn, size);
    if (
      !await crypto.subtle.verify(
        "HMAC",
        key,
        response.subarray(4),
        message(2, family, challenge, body),
      )
    ) return unavailable;
    const result = JSON.parse(decoder.decode(body));
    if (
      !result || !Object.hasOwn(result, "data") ||
      !(result.error === null || typeof result.error?.code === "string")
    ) return unavailable;
    return result;
  } catch {
    return unavailable;
  } finally {
    clearTimeout(timer);
    try {
      conn?.close();
    } catch { /* timeout already closed the socket */ }
  }
}
export async function nativeService<T>(
  family: string,
  name: string,
  args: unknown,
  legacy: Legacy<T>,
): Promise<Result<T>> {
  if (!families.has(family)) return unavailable;
  let native: boolean;
  try {
    native = nativeWorkerEnabled(family);
  } catch {
    return unavailable;
  }
  if (!native) return await legacy();
  return workerRequest<T>(family, name, JSON.stringify(args ?? {}));
}

// User calls are restricted to the configured same-origin CMS. Never send
// service credentials to Caddy, nor follow a redirect with a caller's token.
export function cmsRequest(
  token: string | null,
  name: string,
  json: string,
  signal: AbortSignal,
) {
  const app = new URL(Deno.env.get("PORTAL_APP_ORIGIN") ?? "");
  const base = new URL(Deno.env.get("SUPABASE_PUBLIC_URL") ?? "");
  if (
    !valid(name) || app.protocol !== "https:" || base.origin !== app.origin ||
    app.username || app.password || app.search || app.hash || app.pathname !== "/" ||
    base.username || base.password || base.search || base.hash ||
    base.pathname.replace(/\/$/, "") !== "/backend"
  ) throw new Error("invalid backend");
  const headers = new Headers({ "content-type": "application/json" });
  if (token === null) {
    const key = Deno.env.get("LUMINOVIA_FINANCE_PUBLISHABLE_KEY") ?? "";
    if (!/^sb_publishable_[A-Za-z0-9_-]+$/.test(key)) {
      throw new Error("missing public key");
    }
    headers.set("apikey", key);
  } else {
    if (
      !token || /\s/.test(token) || token.startsWith("sb_secret_") ||
      token === Deno.env.get("SUPABASE_SERVICE_ROLE_KEY") ||
      token === Deno.env.get("SUPABASE_ANON_KEY")
    ) throw new Error("invalid session");
    headers.set("authorization", "Bearer " + token);
  }
  return fetch(new URL("/backend/rest/v1/rpc/" + name, app.origin), {
    method: "POST",
    headers,
    redirect: "error",
    signal,
    body: json,
  });
}
async function cms<T>(
  token: string | null,
  name: string,
  args: unknown,
  legacy: Legacy<T>,
): Promise<Result<T>> {
  let native: boolean;
  try {
    native = nativeEnabled("PORTAL_RUST_EDGE_USERS");
  } catch {
    return unavailable;
  }
  if (!native) return await legacy();
  try {
    const response = await cmsRequest(
      token,
      name,
      JSON.stringify(args ?? {}),
      AbortSignal.timeout(12000),
    );
    if (response.status === 204) return { data: null, error: null };
    const json = JSON.parse(
      decoder.decode(await boundedBytes(response, 8 * 1024 * 1024)),
    );
    if (response.ok) return { data: json, error: null };
    return typeof json?.code === "string"
      ? { data: null, error: json }
      : unavailable;
  } catch {
    return unavailable;
  }
}
export function nativePublic<T>(
  name: string,
  args: unknown,
  legacy: Legacy<T>,
) {
  if (
    ![
      "academy_pwa_manifest",
      "read_academy_pwa_icon",
      "installation_capabilities",
    ].includes(name)
  ) return Promise.resolve(unavailable);
  return cms<T>(null, name, args, legacy);
}
export function nativeUser<T>(
  token: string,
  name: string,
  args: unknown,
  legacy: Legacy<T>,
) {
  return cms<T>(token, name, args, legacy);
}

/** Only Rust may resolve the bearer to an admitted actor. Never trust a
 * decoded client claim or fall back to a second identity provider on error. */
export async function nativePortalActor(token: string): Promise<string | null> {
  if (!storageOnly) throw new Error("storage-only actor lookup required");
  const { data, error } = await cms<unknown>(
    token,
    "portal_access",
    { p_include_actor: true },
    async () => unavailable,
  );
  return !error && typeof data === "string" &&
      /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/.test(data)
    ? data
    : null;
}
