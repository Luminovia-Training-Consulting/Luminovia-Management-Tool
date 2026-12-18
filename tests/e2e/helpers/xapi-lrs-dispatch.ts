// Reference behavior for the JavaScript fixture harness only. Production uses luminovia-maintenance.
/** Advance per-course delivery checkpoints using the existing role-scoped xAPI export. */
import { createHash, randomUUID } from "node:crypto";
import { readFile, rename, rm, writeFile } from "node:fs/promises";
import { resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { createClient } from "@supabase/supabase-js";
import { z } from "zod";
import { courseXapiArchiveSchema } from "../../../src/features/learning/xapi-schema";

const retryable = new Set([408, 429, 500, 502, 503, 504]);
const hour = 3_600_000;
const day = 24 * hour;
const timestamp = z.iso.datetime({ offset: true });
const maxPendingRanges = Math.ceil(Math.log2(day + hour)) + 1;
const courseList = z
  .strictObject({
    courses: z
      .array(z.strictObject({ id: z.uuid(), from: timestamp }))
      .min(1)
      .max(32),
  })
  .refine(
    ({ courses }) =>
      new Set(courses.map(({ id }) => id)).size === courses.length,
  );
const checkpoint = z.strictObject({
  version: z.literal(1),
  destination: z
    .string()
    .regex(/^[a-f0-9]{64}$/)
    .optional(),
  courses: z.record(z.uuid(), timestamp),
  pending: z
    .record(
      z.uuid(),
      z
        .strictObject({
          configured_start: timestamp,
          anchor: timestamp,
          ranges: z
            .array(z.tuple([z.number().int(), z.number().int()]))
            .min(1)
            .max(maxPendingRanges),
        })
        .refine(({ configured_start, anchor, ranges }) => {
          const start = Date.parse(configured_start);
          const next = Date.parse(anchor);
          const until = ranges.at(-1)?.[1];
          return (
            start <= next &&
            ranges[0]?.[0] >= Math.max(start, next - hour) &&
            until !== undefined &&
            until > next &&
            until <= next + day &&
            ranges.every(
              ([lower, upper], index) =>
                lower < upper &&
                (index === 0 || lower === ranges[index - 1][1]),
            )
          );
        }),
    )
    .optional(),
});
type CheckpointState = z.infer<typeof checkpoint>;
type DispatchReport = {
  course: string;
  through: string;
  submitted: number;
  retries: number;
  failure: string | number | null;
  monitor_failed?: boolean;
};

const iso = (instant: number) => new Date(instant).toISOString();

function xapiServiceUrl(value: string | undefined): URL {
  const target = new URL(value ?? "");
  if (
    target.username ||
    target.password ||
    target.search ||
    target.hash ||
    (target.protocol !== "https:" &&
      !(
        target.protocol === "http:" &&
        ["127.0.0.1", "[::1]", "localhost"].includes(target.hostname)
      ))
  ) {
    throw new Error("The service URL must use HTTPS, or HTTP on loopback");
  }
  return target;
}

async function deliverXapiArchive(
  archive: unknown,
  configuration: { endpoint: string; username: string; password: string },
) {
  const { statements, xapi_version } = courseXapiArchiveSchema.parse(archive);
  const target = xapiServiceUrl(configuration.endpoint);
  if (
    !configuration.username ||
    configuration.username.includes(":") ||
    !configuration.password
  ) {
    throw new Error(
      "LRS Basic authentication requires a username and password",
    );
  }
  target.pathname = target.pathname.replace(/\/*$/, "/") + "statements";
  const authorization =
    "Basic " +
    Buffer.from(`${configuration.username}:${configuration.password}`).toString(
      "base64",
    );
  let submitted = 0;
  let retries = 0;
  for (const statement of statements) {
    target.searchParams.set("statementId", statement.id);
    const body = JSON.stringify(statement);
    for (let attempt = 0; attempt < 3; attempt += 1) {
      let response: Response | undefined;
      try {
        response = await fetch(target, {
          method: "PUT",
          redirect: "manual",
          signal: AbortSignal.timeout(10_000),
          headers: {
            Authorization: authorization,
            "Content-Type": "application/json",
            "X-Experience-API-Version": xapi_version,
          },
          body,
        });
      } catch {
        // A timeout or lost receipt may hide an accepted write. A repeated
        // PUT with the same statement ID and body is safe.
      }
      if (response?.body) await response.body.cancel().catch(() => {});
      if (response?.status === 204) {
        submitted += 1;
        break;
      }
      const status = response?.status ?? 0;
      if (attempt === 2 || (status !== 0 && !retryable.has(status))) {
        return {
          submitted,
          retries,
          pending: statements.length - submitted,
          failure: status || ("transport" as const),
        };
      }
      retries += 1;
      const after = response?.headers.get("retry-after");
      const serverDelay =
        after && /^\d+$/.test(after) ? Number(after) * 1000 : 0;
      await delay(Math.min(5000, Math.max(serverDelay, 250 * 2 ** attempt)));
    }
  }
  return { submitted, retries, pending: 0, failure: null };
}

/** Failures keep the first unconfirmed time window eligible for an identical-ID retry. */
async function dispatchCourseArchives({
  courses,
  state,
  exportWindow,
  deliver,
  save,
  now = Date.now(),
}: {
  courses: Array<{ id: string; from: string }>;
  state: CheckpointState;
  exportWindow: (id: string, from: string, until: string) => Promise<unknown>;
  deliver: (archive: unknown) => Promise<{
    submitted: number;
    retries: number;
    failure: string | number | null;
  }>;
  save: (next: CheckpointState) => Promise<void>;
  now?: number;
}): Promise<DispatchReport[]> {
  const latest = now - 5 * 60_000;
  const reports: DispatchReport[] = [];
  for (const { id, from } of courses) {
    let remaining = 12;
    const configuredStart = Date.parse(from);
    const previous = Date.parse(state.courses[id] ?? from);
    let next = Math.max(configuredStart, previous);
    const report: DispatchReport = {
      course: id,
      through: iso(next),
      submitted: 0,
      retries: 0,
      failure: null,
    };
    while (next < latest && remaining > 0) {
      const previousWork = state.pending?.[id];
      const anchor = iso(next);
      const configured_start = iso(configuredStart);
      const resume =
        previousWork?.anchor === anchor &&
        previousWork.configured_start === configured_start
          ? previousWork.ranges
          : null;
      const until = resume?.at(-1)?.[1] ?? Math.min(next + day, latest);
      if (until > latest) break;
      const start = Math.max(configuredStart, next - hour);
      let pending: Array<[number, number]> = resume
        ? resume.map(([lower, upper]) => [lower, upper])
        : [[start, until]];
      const firstUnconfirmedStart = pending[0][0];
      try {
        while (pending.length && remaining > 0) {
          remaining -= 1;
          const [[lower, upper], ...later] = pending;
          const archive = await exportWindow(id, iso(lower), iso(upper));
          if (
            typeof archive === "object" &&
            archive !== null &&
            "overflow" in archive &&
            archive.overflow
          ) {
            const midpoint = lower + Math.floor((upper - lower) / 2);
            if (midpoint === lower) throw new Error("window_too_dense");
            pending = [[lower, midpoint], [midpoint, upper], ...later];
            continue;
          }
          const receipt = await deliver(archive);
          report.submitted += receipt.submitted;
          report.retries += receipt.retries;
          if (receipt.failure !== null) {
            report.failure = receipt.failure;
            break;
          }
          pending = later;
        }
      } catch (error) {
        report.failure =
          error instanceof Error && error.message === "window_too_dense"
            ? error.message
            : "export_or_checkpoint";
      }
      try {
        if (pending.length) {
          if (
            report.failure === null ||
            pending[0][0] > firstUnconfirmedStart
          ) {
            const progress = {
              ...state.pending,
              [id]: { configured_start, anchor, ranges: pending },
            };
            await save({ ...state, pending: progress });
            state.pending = progress;
          }
          report.failure ??= "window_budget";
          break;
        }
        const completed = iso(until);
        const { pending: previousPending, ...confirmed } = state;
        const progress = { ...previousPending };
        delete progress[id];
        const updated: CheckpointState = {
          ...confirmed,
          courses: { ...state.courses, [id]: completed },
          ...(Object.keys(progress).length ? { pending: progress } : {}),
        };
        await save(updated);
        state.courses[id] = completed;
        if (updated.pending) state.pending = updated.pending;
        else delete state.pending;
        report.through = completed;
        next = until;
      } catch {
        report.failure = "export_or_checkpoint";
        break;
      }
    }
    reports.push(report);
  }
  return reports;
}

async function readCheckpoint(path: string): Promise<CheckpointState> {
  try {
    return checkpoint.parse(JSON.parse(await readFile(path, "utf8")));
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT")
      return { version: 1, courses: {} };
    throw error;
  }
}

async function saveCheckpoint(
  path: string,
  state: CheckpointState,
): Promise<void> {
  const temporary = `${path}.${randomUUID()}.tmp`;
  await writeFile(temporary, `${JSON.stringify(state)}\n`, {
    flag: "wx",
    mode: 0o600,
  });
  try {
    await rename(temporary, path);
  } finally {
    await rm(temporary, { force: true });
  }
}

function nativePortal(
  portal: URL,
  env: Record<string, string | undefined>,
): boolean {
  const flag = env.PORTAL_RUST_EDGE_USERS ?? "0";
  const storage = env.PORTAL_RUST_STORAGE_ONLY ?? "0";
  if (!["0", "1"].includes(storage) || (storage === "1" && flag !== "1")) {
    throw new Error("Invalid portal transport mode");
  }
  if (flag === "0") return false;
  if (flag !== "1") throw new Error("Invalid portal transport mode");
  const app = xapiServiceUrl(env.PORTAL_APP_ORIGIN ?? portal.origin);
  const base = xapiServiceUrl(env.SUPABASE_PUBLIC_URL ?? portal.href);
  if (
    app.protocol !== "https:" ||
    app.pathname !== "/" ||
    portal.origin !== app.origin ||
    base.origin !== app.origin ||
    ![portal, base].every((u) =>
      ["/backend", "/backend/"].includes(u.pathname),
    ) ||
    !/^sb_publishable_[A-Za-z0-9_-]+$/.test(
      env.LMS_XAPI_PORTAL_PUBLISHABLE_KEY ?? "",
    )
  ) {
    throw new Error("Invalid native portal configuration");
  }
  return true;
}

type RpcResult = { data: unknown; error: { code?: string } | null };

async function nativeUser(
  portal: URL,
  token: string,
  name: string,
  args: Record<string, unknown>,
): Promise<RpcResult> {
  const failed: RpcResult = { data: null, error: { code: "08006" } };
  if (
    !["course_xapi_statements", "report_course_xapi_delivery"].includes(name) ||
    typeof token !== "string" ||
    !token ||
    /\s/.test(token) ||
    token.startsWith("sb_secret_")
  )
    return failed;
  try {
    const response = await fetch(
      new URL("/backend/rest/v1/rpc/" + name, portal.origin),
      {
        method: "POST",
        headers: {
          authorization: "Bearer " + token,
          "content-type": "application/json",
        },
        redirect: "error",
        signal: AbortSignal.timeout(15_000),
        body: JSON.stringify(args),
      },
    );
    if (!response.body) return failed;
    const chunks: Uint8Array[] = [];
    let size = 0;
    const reader = response.body.getReader();
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      size += value.length;
      if (size > 8 * 1024 * 1024) return failed;
      chunks.push(value);
    }
    const result = JSON.parse(
      new TextDecoder("utf-8", { fatal: true }).decode(Buffer.concat(chunks)),
    ) as { code?: string };
    if (response.ok) return { data: result, error: null };
    if (result?.code === "54000")
      return { data: null, error: { code: "54000" } };
  } catch {
    // Surface transport errors without logging the response or retrying via REST.
  }
  return failed;
}

export async function runXapiDispatchCli(
  configFile: string,
  stateFile: string,
  env: Record<string, string | undefined> = process.env,
  now = Date.now(),
): Promise<DispatchReport[]> {
  if (!configFile || !stateFile || resolve(configFile) === resolve(stateFile)) {
    throw new Error("Pass a course list and a different checkpoint filename");
  }
  const { courses } = courseList.parse(
    JSON.parse(await readFile(configFile, "utf8")),
  );
  const state = await readCheckpoint(stateFile);
  const portal = xapiServiceUrl(env.LMS_XAPI_PORTAL_URL);
  const native = nativePortal(portal, env);
  const lrs = {
    endpoint: xapiServiceUrl(env.LMS_XAPI_LRS_ENDPOINT).href,
    username: env.LMS_XAPI_LRS_USERNAME ?? "",
    password: env.LMS_XAPI_LRS_PASSWORD ?? "",
  };
  if (!lrs.username || lrs.username.includes(":") || !lrs.password) {
    throw new Error(
      "LRS Basic authentication requires a username and password",
    );
  }
  const supabase = createClient(
    portal.href,
    env.LMS_XAPI_PORTAL_PUBLISHABLE_KEY ?? "",
    {
      auth: {
        persistSession: false,
        autoRefreshToken: false,
        detectSessionInUrl: false,
      },
      global: {
        fetch: (url, init) => {
          const target = new URL(url instanceof Request ? url.url : url);
          if (
            target.origin !== portal.origin ||
            target.username ||
            target.password
          ) {
            throw new Error("Invalid portal origin");
          }
          const timeout = AbortSignal.timeout(15_000);
          return fetch(url, {
            ...init,
            redirect: "error",
            signal: init?.signal
              ? AbortSignal.any([init.signal, timeout])
              : timeout,
          });
        },
      },
    },
  );
  const { data, error } = await supabase.auth.signInWithPassword({
    email: env.LMS_XAPI_PORTAL_EMAIL ?? "",
    password: env.LMS_XAPI_PORTAL_PASSWORD ?? "",
  });
  const principal = data?.session?.user?.id;
  if (error || !principal) throw new Error("Portal authentication failed");
  const accessToken = data.session.access_token;
  const userRpc: (
    name: string,
    args: Record<string, unknown>,
  ) => PromiseLike<RpcResult> = native
    ? (name, args) => nativeUser(portal, accessToken, name, args)
    : (name, args) => supabase.rpc(name, args);
  const destination = createHash("sha256")
    .update(
      JSON.stringify([
        portal.href.replace(/\/+$/, ""),
        principal,
        lrs.endpoint.replace(/\/+$/, ""),
        lrs.username,
      ]),
    )
    .digest("hex");
  if (state.destination && state.destination !== destination) {
    throw new Error(
      "xAPI checkpoint belongs to a different source or destination",
    );
  }
  if (
    !state.destination &&
    (Object.keys(state.courses).length ||
      Object.keys(state.pending ?? {}).length)
  ) {
    if (env.LMS_XAPI_ADOPT_LEGACY_CHECKPOINT !== "1") {
      throw new Error(
        "Verify the original xAPI route before adopting a legacy checkpoint",
      );
    }
    await saveCheckpoint(stateFile, { ...state, destination });
  }
  state.destination = destination;
  const reports = await dispatchCourseArchives({
    courses,
    state,
    now,
    exportWindow: async (id, from, until) => {
      const result = await userRpc("course_xapi_statements", {
        p_run_id: id,
        p_from: from,
        p_until: until,
      });
      if (result.error?.code === "54000") return { overflow: true };
      if (result.error) throw new Error("Portal export failed");
      return result.data;
    },
    deliver: (archive) => deliverXapiArchive(archive, lrs),
    save: (next) => saveCheckpoint(stateFile, next),
  });
  if (env.LMS_XAPI_MONITOR === "1") {
    for (const report of reports) {
      const { data: confirmed, error: reportError } = await userRpc(
        "report_course_xapi_delivery",
        {
          p_run_id: report.course,
          p_through: report.through,
          p_submitted: report.submitted,
          p_retries: report.retries,
          p_failure:
            typeof report.failure === "number" || report.failure === "transport"
              ? "delivery"
              : report.failure,
        },
      );
      if (reportError || confirmed !== true) report.monitor_failed = true;
    }
  }
  return reports;
}
