// Explicitly opted-in teaching snapshots contain only titles, instants and zones.
// Auth generations and transaction cancellation prevent cross-account persistence.
import { DateTime } from "luxon";
import type { Session } from "@supabase/supabase-js";
import { z } from "zod";
import { requireOnline } from "../../lib/online";
import { validZone } from "../../lib/dates";
import { checkedMutationSession } from "../auth/mutation-session";
import {
  matchesNativeSession,
  sessionCacheBoundary,
} from "../auth/session-cache-boundary";
import { calendarExportSchema } from "./ical";

const eventSchema = z
  .object({
    title: z.string().max(200),
    starts_at: z.string().datetime({ offset: true }),
    ends_at: z.string().datetime({ offset: true }),
    time_zone: z.string().refine(validZone),
  })
  .strict();
const offlineScheduleSchema = z
  .object({
    actor: z.string().uuid(),
    session: z.string().max(45).optional(),
    saved_at: z.string().datetime({ offset: true }),
    expires_at: z.string().datetime({ offset: true }),
    items: z.array(eventSchema).max(500),
  })
  .strict();
export type OfflineScheduleSnapshot = z.infer<typeof offlineScheduleSchema>;
type SnapshotOwner = Pick<OfflineScheduleSnapshot, "actor" | "session">;
const databaseName = "luminovia-offline-schedule";
const databaseVersion = 2;
let identity: string | null | undefined;
let sessionBoundary: string | undefined;
let generation = 0;
let serial: Promise<unknown> = Promise.resolve();
let storeRevision = 0;
let synchronization: BroadcastChannel | null = null;
const listeners = new Set<() => void>(),
  requests = new Set<AbortController>(),
  transactions = new Set<IDBTransaction>();

function announce() {
  storeRevision++;
  for (const listener of listeners) listener();
}

/** A cold reader must receive clears before it ever sends one. */
function offlineSynchronization() {
  if (!synchronization && typeof BroadcastChannel !== "undefined") {
    try {
      synchronization = new BroadcastChannel("luminovia-offline-schedule");
      synchronization.onmessage = (event: MessageEvent<unknown>) => {
        // The sender has already committed. A delayed notice must never
        // remove, or cancel writing, a subsequent explicit opt-in.
        if (event.data === "changed" || event.data === "clear") announce();
      };
    } catch {
      // The local snapshot remains usable when cross-tab messaging is unavailable.
    }
  }
  return synchronization;
}

/** Send only a change signal, after the shared store has committed. */
function announceCommittedChange() {
  announce();
  try {
    offlineSynchronization()?.postMessage("changed");
  } catch {
    // The durable epoch still protects writes when messaging is unavailable.
  }
}

function invalidatePendingWork() {
  generation++;
  for (const request of requests) request.abort();
  requests.clear();
  for (const transaction of transactions) {
    try {
      transaction.abort();
    } catch {
      // Completed transactions have no remaining writes to cancel.
    }
  }
  transactions.clear();
  announce();
}

export function subscribeOfflineSchedule(listener: () => void) {
  if (!listeners.size) window.addEventListener("focus", announce);
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
    if (!listeners.size) window.removeEventListener("focus", announce);
  };
}

export const offlineScheduleRevision = () => storeRevision;

function enqueue<T>(operation: () => Promise<T>): Promise<T> {
  const result = serial.then(operation, operation);
  serial = result.then(
    () => {},
    () => {},
  );
  return result;
}

const cancelled = () =>
  new DOMException("Offline storage cancelled", "AbortError");

/** Keep the epoch and snapshot in one transaction on every tab. */
function inSnapshotStore<T>(
  mode: IDBTransactionMode,
  run: (table: IDBObjectStore, result: (value: T) => void) => void,
  valid?: () => boolean,
): Promise<T> {
  return new Promise((resolve, reject) => {
    const open = indexedDB.open(databaseName, databaseVersion);
    let blocked = false;
    open.onupgradeneeded = () => {
      if (!open.result.objectStoreNames.contains("snapshot"))
        open.result.createObjectStore("snapshot");
    };
    open.onblocked = () => {
      blocked = true;
      reject(new Error("offline_storage_unavailable"));
    };
    open.onerror = () => reject(new Error("offline_storage_unavailable"));
    open.onsuccess = () => {
      const database = open.result;
      database.onversionchange = () => database.close();
      if (blocked || (valid && !valid())) {
        database.close();
        reject(cancelled());
        return;
      }
      const transaction = database.transaction("snapshot", mode);
      transactions.add(transaction);
      let output: T;
      transaction.oncomplete = () => {
        transactions.delete(transaction);
        database.close();
        resolve(output);
      };
      transaction.onabort = transaction.onerror = () => {
        transactions.delete(transaction);
        database.close();
        reject(cancelled());
      };
      run(transaction.objectStore("snapshot"), (value) => (output = value));
    };
  });
}

function sameOwner(left: SnapshotOwner, right: SnapshotOwner) {
  return left.actor === right.actor && left.session === right.session;
}

function storageEpoch(valid: () => boolean) {
  return inSnapshotStore<string | undefined>(
    "readonly",
    (table, result) => {
      const request = table.get("epoch");
      request.onsuccess = () => result(request.result);
    },
    valid,
  );
}

function saveSnapshot(
  snapshot: OfflineScheduleSnapshot,
  epoch: string | undefined,
  valid: () => boolean,
) {
  return inSnapshotStore<boolean>(
    "readwrite",
    (table, result) => {
      const request = table.get("epoch");
      request.onsuccess = () => {
        const current = request.result === epoch && valid();
        if (current) table.put(snapshot, "current");
        result(current);
      };
    },
    valid,
  );
}

async function clearSnapshot(owner?: SnapshotOwner) {
  const removed = await inSnapshotStore<boolean>(
    "readwrite",
    (table, result) => {
      const request = table.get("current");
      request.onsuccess = () => {
        const snapshot = offlineScheduleSchema.safeParse(request.result);
        const scoped =
          !owner || !snapshot.success || sameOwner(snapshot.data, owner);
        if (scoped) {
          table.delete("current");
          table.put(crypto.randomUUID(), "epoch");
        }
        result(scoped);
      };
    },
  );
  if (removed) announceCommittedChange();
}

/** Called synchronously BEFORE Auth exposes another identity or clears it. */
export function synchronizeOfflineActor(
  actor: string | null,
  session: string | null = null,
) {
  const nextSession = session ?? undefined;
  if (identity === actor && sessionBoundary === nextSession) return;
  const previous = identity
    ? { actor: identity, session: sessionBoundary }
    : undefined;
  identity = actor;
  sessionBoundary = nextSession;
  invalidatePendingWork();
  if (typeof indexedDB === "undefined") return;
  offlineSynchronization();
  if (previous) void enqueue(() => clearSnapshot(previous)).catch(() => {});
  if (actor) void readOfflineSchedule(actor).catch(() => {});
}

/** Read the current actor's snapshot without deleting another live session's copy. */
export async function readOfflineSchedule(
  actor: string,
  now?: number,
): Promise<OfflineScheduleSnapshot | null> {
  if (identity !== actor) return null;
  const stamp = generation;
  const owner = { actor, session: sessionBoundary };
  const valid = () => identity === actor && generation === stamp;
  try {
    const result = await enqueue(() =>
      inSnapshotStore<OfflineScheduleSnapshot | null>(
        "readwrite",
        (table, finish) => {
          const request = table.get("current");
          request.onsuccess = () => {
            const parsed = offlineScheduleSchema.safeParse(request.result);
            if (!parsed.success) {
              if (request.result !== undefined) table.delete("current");
              finish(null);
              return;
            }
            const snapshot = parsed.data;
            if (!sameOwner(snapshot, owner)) {
              finish(null);
              return;
            }
            const currentTime = now ?? Date.now();
            const saved = Date.parse(snapshot.saved_at);
            const expires = Date.parse(snapshot.expires_at);
            const fresh =
              expires > currentTime &&
              saved <= currentTime + 60000 &&
              expires > saved &&
              expires - saved <= 7 * 86400000;
            if (!fresh) table.delete("current");
            finish(fresh ? snapshot : null);
          };
        },
        valid,
      ),
    );
    return valid() ? result : null;
  } catch (error) {
    if (!valid()) return null;
    throw error;
  }
}

/** Clear the current session's snapshot and fence older writes from every tab. */
export async function clearOfflineSchedule(expected?: Session | null) {
  if (
    expected !== undefined &&
    (!expected ||
      expected.user.id !== identity ||
      (sessionCacheBoundary(expected.access_token) ?? undefined) !==
        sessionBoundary)
  )
    return;
  const owner = identity
    ? { actor: identity, session: sessionBoundary }
    : undefined;
  invalidatePendingWork();
  await enqueue(() => clearSnapshot(owner));
}

/** Fetch and persist only the initiating native session's fresh teaching snapshot. */
export async function refreshOfflineSchedule(
  actor: string,
  expected: Session | null,
) {
  requireOnline();
  if (identity !== actor) throw new Error("offline_actor_changed");
  const stamp = generation;
  const controller = new AbortController();
  const valid = () =>
    !controller.signal.aborted && identity === actor && generation === stamp;
  requests.add(controller);
  try {
    const epoch = await enqueue(() => storageEpoch(valid));
    const { client, session } = await checkedMutationSession(actor, expected);
    if (
      (sessionCacheBoundary(session.access_token) ?? undefined) !==
        sessionBoundary ||
      controller.signal.aborted ||
      identity !== actor ||
      stamp !== generation
    )
      throw new Error("offline_actor_changed");
    const verified = await client.auth.getUser(session.access_token);
    if (
      verified.error ||
      verified.data.user?.id !== actor ||
      controller.signal.aborted ||
      identity !== actor ||
      stamp !== generation
    )
      throw new Error("offline_verified_identity_required");
    const start = DateTime.utc().startOf("day");
    const { data, error } = await client
      .rpc("export_my_calendar", {
        p_from: start.toISO(),
        p_until: start.plus({ days: 30 }).toISO(),
        p_include_private: false,
      })
      .setHeader("Authorization", `Bearer ${session.access_token}`)
      .abortSignal(controller.signal);
    if (error) throw error;
    if (controller.signal.aborted || identity !== actor || stamp !== generation)
      throw new DOMException("Offline snapshot cancelled", "AbortError");
    const events = calendarExportSchema.parse(data);
    if (events.some((event) => event.kind !== "assignment"))
      throw new Error("offline_private_event_rejected");
    const now = Date.now();
    const snapshot = offlineScheduleSchema.parse({
      actor,
      ...(sessionBoundary ? { session: sessionBoundary } : {}),
      saved_at: new Date(now).toISOString(),
      expires_at: new Date(now + 7 * 86400000).toISOString(),
      items: events.map((event) => ({
        title: event.title,
        starts_at: event.starts_at,
        ends_at: event.ends_at,
        time_zone: event.time_zone,
      })),
    });
    await enqueue(async () => {
      // Auth storage can change in another tab before its event arrives here.
      const latest = await client.auth.getSession();
      if (
        latest.error ||
        !matchesNativeSession(session, latest.data.session) ||
        controller.signal.aborted ||
        identity !== actor ||
        stamp !== generation
      )
        throw new DOMException("Offline snapshot cancelled", "AbortError");
      if (!(await saveSnapshot(snapshot, epoch, valid))) throw cancelled();
      if (
        controller.signal.aborted ||
        identity !== actor ||
        stamp !== generation
      )
        throw new DOMException("Offline snapshot cancelled", "AbortError");
    });
    announceCommittedChange();
    return snapshot;
  } finally {
    requests.delete(controller);
  }
}
