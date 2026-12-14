/** Advance per-course delivery checkpoints using the existing role-scoped xAPI export. */
import { createHash, randomUUID } from "node:crypto";
import { readFile, rename, rm, writeFile } from "node:fs/promises";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { createClient } from "@supabase/supabase-js";
import { z } from "zod";
import { deliverXapiArchive, xapiServiceUrl } from "./xapi-lrs-delivery.mjs";

const hour = 3_600_000;
const day = 24 * hour;
const timestamp = z.iso.datetime({ offset: true });
// A daily window and its one-hour overlap can only split this many times at millisecond precision.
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
  destination: z.string().regex(/^[a-f0-9]{64}$/).optional(),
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
const iso = (instant) => new Date(instant).toISOString();

/** Failures keep the first unconfirmed time window eligible for an identical-ID retry. */
export async function dispatchCourseArchives({
  courses,
  state,
  exportWindow,
  deliver,
  save,
  now = Date.now(),
}) {
  const latest = now - 5 * 60_000;
  const reports = [];
  for (const { id, from } of courses) {
    let remaining = 12;
    const configuredStart = Date.parse(from);
    const previous = Date.parse(state.courses[id] ?? from);
    let next = Math.max(configuredStart, previous);
    const report = {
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
      const until = resume?.at(-1)[1] ?? Math.min(next + day, latest);
      if (until > latest) break;
      // A short overlap picks up late commits. The LRS receives the same
      // statement ID and payload for facts it has already acknowledged.
      const start = Math.max(configuredStart, next - hour);
      let pending = resume ?? [[start, until]];
      const firstUnconfirmedStart = pending[0][0];
      try {
        while (pending.length && remaining > 0) {
          remaining -= 1;
          const [[lower, upper], ...later] = pending;
          const archive = await exportWindow(id, iso(lower), iso(upper));
          if (archive?.overflow) {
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
          error?.message === "window_too_dense"
            ? error.message
            : "export_or_checkpoint";
      }
      try {
        if (pending.length) {
          // Keep completed split ranges out of the retry even after a failure.
          // The public checkpoint stays at the start of the incomplete window.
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
        const updated = {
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

async function readCheckpoint(path) {
  try {
    return checkpoint.parse(JSON.parse(await readFile(path, "utf8")));
  } catch (error) {
    if (error.code === "ENOENT") return { version: 1, courses: {} };
    throw error;
  }
}

/** The operator runs one process per checkpoint with its service-manager lock. */
async function saveCheckpoint(path, state) {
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

// xAPI uses the signed-in operator. A native request never sees an LRS
// password, service credential or a redirect to another origin.
function nativePortal(portal, env) {
  const flag = env.PORTAL_RUST_EDGE_USERS ?? "0";
  const storage = env.PORTAL_RUST_STORAGE_ONLY ?? "0";
  if (!["0", "1"].includes(storage) ||
    (storage === "1" && (flag !== "1"))) {
    throw new Error("Invalid portal transport mode");
  }
  if (flag === "0") return false;
  if (flag !== "1") throw new Error("Invalid portal transport mode");
  const app = xapiServiceUrl(env.PORTAL_APP_ORIGIN ?? portal.origin);
  const base = xapiServiceUrl(env.SUPABASE_PUBLIC_URL ?? portal.href);
  if (app.protocol !== "https:" || app.pathname !== "/" ||
    portal.origin !== app.origin || base.origin !== app.origin ||
    ![portal, base].every((u) => ["/backend", "/backend/"].includes(u.pathname)) ||
    !/^sb_publishable_[A-Za-z0-9_-]+$/.test(env.LMS_XAPI_PORTAL_PUBLISHABLE_KEY ?? "")) {
    throw new Error("Invalid native portal configuration");
  }
  return true;
}

async function nativeUser(portal, token, name, args) {
  const failed = { data: null, error: { code: "08006" } };
  if (!["course_xapi_statements", "report_course_xapi_delivery"].includes(name) ||
      typeof token !== "string" || !token || /\s/.test(token) ||
      token.startsWith("sb_secret_")) return failed;
  try {
    const response = await fetch(new URL("/backend/rest/v1/rpc/" + name, portal.origin), {
      method: "POST",
      headers: { authorization: "Bearer " + token, "content-type": "application/json" },
      redirect: "error",
      signal: AbortSignal.timeout(15_000),
      body: JSON.stringify(args),
    });
    const chunks = [];
    let size = 0;
    for await (const chunk of response.body) {
      size += chunk.length;
      if (size > 8 * 1024 * 1024) return failed;
      chunks.push(chunk);
    }
    const result = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(Buffer.concat(chunks)));
    if (response.ok) return { data: result, error: null };
    if (result?.code === "54000") return { data: null, error: { code: "54000" } };
  } catch {
    // Surface transport errors without logging the response or retrying via REST.
  }
  return failed;
}

export async function runXapiDispatchCli(
  configFile,
  stateFile,
  env = process.env,
  now = Date.now(),
) {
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
    username: env.LMS_XAPI_LRS_USERNAME,
    password: env.LMS_XAPI_LRS_PASSWORD,
  };
  if (!lrs.username || lrs.username.includes(":") || !lrs.password) {
    throw new Error("LRS Basic authentication requires a username and password");
  }
  const supabase = createClient(
    portal.href,
    env.LMS_XAPI_PORTAL_PUBLISHABLE_KEY,
    {
      auth: {
        persistSession: false,
        autoRefreshToken: false,
        detectSessionInUrl: false,
      },
      global: {
        fetch: (url, init) => {
          const target = new URL(url instanceof Request ? url.url : url);
          if (target.origin !== portal.origin || target.username || target.password) {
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
    email: env.LMS_XAPI_PORTAL_EMAIL,
    password: env.LMS_XAPI_PORTAL_PASSWORD,
  });
  const principal = data?.session?.user?.id;
  if (error || !principal) throw new Error("Portal authentication failed");
  const userRpc = native
    ? (name, args) => nativeUser(portal, data.session.access_token, name, args)
    : (name, args) => supabase.rpc(name, args);
  const destination = createHash("sha256")
    .update(JSON.stringify([
      portal.href.replace(/\/+$/, ""), principal,
      lrs.endpoint.replace(/\/+$/, ""), lrs.username,
    ]))
    .digest("hex");
  if (state.destination && state.destination !== destination) {
    throw new Error("xAPI checkpoint belongs to a different source or destination");
  }
  if (!state.destination && (Object.keys(state.courses).length || Object.keys(state.pending ?? {}).length)) {
    if (env.LMS_XAPI_ADOPT_LEGACY_CHECKPOINT !== "1") {
      throw new Error("Verify the original xAPI route before adopting a legacy checkpoint");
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
      const { data: confirmed, error } = await userRpc(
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
      if (error || confirmed !== true) report.monitor_failed = true;
    }
  }
  return reports;
}

if (
  process.argv[1] &&
  resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  try {
    if (process.argv.length !== 4)
      throw new Error("Pass a course list and a delivery checkpoint");
    const report = await runXapiDispatchCli(process.argv[2], process.argv[3]);
    console.log(JSON.stringify(report));
    if (
      report.some(
        ({ failure, monitor_failed }) => failure !== null || monitor_failed,
      )
    )
      process.exitCode = 1;
  } catch {
    console.error(
      "Could not load xAPI dispatch configuration, checkpoint or portal session. Check the original source and LRS for this checkpoint.",
    );
    process.exitCode = 1;
  }
}
