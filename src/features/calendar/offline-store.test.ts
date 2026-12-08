import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { Session } from "@supabase/supabase-js";
import { IDBFactory } from "fake-indexeddb";
import {
  clearOfflineSchedule,
  readOfflineSchedule,
  refreshOfflineSchedule,
  synchronizeOfflineActor,
} from "./offline-store";

const mocks = vi.hoisted(() => ({
  rpc: vi.fn(),
  getUser: vi.fn(),
  getSession: vi.fn(),
  setHeader: vi.fn(),
  online: true,
  signals: [] as AbortSignal[],
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    auth: { getUser: mocks.getUser, getSession: mocks.getSession },
    rpc: (...args: unknown[]) => {
      const request = mocks.rpc(...args);
      return {
        setHeader: (name: string, value: string) => {
          mocks.setHeader(name, value);
          return request;
        },
      };
    },
  }),
}));
vi.mock("../../lib/online", () => ({
  requireOnline: () => {
    if (!mocks.online) throw new Error("offline");
  },
}));
const owner = "11111111-1111-4111-8111-111111111111",
  peer = "22222222-2222-4222-8222-222222222222";
const ownerSession: Session = {
  access_token: "fictional-owner-access",
  refresh_token: "fictional-owner-refresh",
  expires_in: 3600,
  token_type: "bearer",
  user: {
    id: owner,
    aud: "authenticated",
    app_metadata: {},
    user_metadata: {},
    created_at: "2026-12-08T00:00:00Z",
  },
};

function nativeSession(
  id: string,
  aal: "aal1" | "aal2",
  revision: string,
): Session {
  const claims = btoa(JSON.stringify({ session_id: id, aal }));
  return { ...ownerSession, access_token: `fictional.${claims}.${revision}` };
}
class BroadcastChannelFixture {
  static latest: BroadcastChannelFixture | undefined;
  onmessage: ((event: MessageEvent<unknown>) => void) | null = null;
  messages: unknown[] = [];

  constructor() {
    BroadcastChannelFixture.latest = this;
  }

  postMessage(message: unknown) {
    this.messages.push(message);
  }

  emit(data: unknown) {
    this.onmessage?.({ data } as MessageEvent<unknown>);
  }
}
const event = {
  id: "33333333-3333-4333-8333-333333333333",
  kind: "assignment",
  title: "Fictional teaching",
  starts_at: "2026-11-18T09:00:00Z",
  ends_at: "2026-11-18T10:00:00Z",
  time_zone: "Europe/Berlin",
  link: "https://PRIVATE.invalid",
  fee: 500,
  contact: "PRIVATE CONTACT",
};

function response(data: unknown) {
  mocks.rpc.mockReturnValue({
    abortSignal: (signal: AbortSignal) => {
      mocks.signals.push(signal);
      return Promise.resolve({ data, error: null });
    },
  });
}

async function raw() {
  return new Promise<unknown>((resolve, reject) => {
    const open = indexedDB.open("luminovia-offline-schedule", 1);
    open.onerror = reject;
    open.onsuccess = () => {
      const database = open.result,
        request = database
          .transaction("snapshot")
          .objectStore("snapshot")
          .get("current");
      request.onsuccess = () => {
        database.close();
        resolve(request.result);
      };
    };
  });
}

beforeEach(async () => {
  vi.stubGlobal("indexedDB", new IDBFactory());
  vi.stubGlobal(
    "BroadcastChannel",
    BroadcastChannelFixture as unknown as typeof BroadcastChannel,
  );
  mocks.online = true;
  mocks.signals = [];
  mocks.getUser.mockResolvedValue({
    data: { user: { id: owner } },
    error: null,
  });
  mocks.getSession.mockReset().mockResolvedValue({
    data: { session: ownerSession },
    error: null,
  });
  response([event]);
  synchronizeOfflineActor(null);
  await clearOfflineSchedule();
  synchronizeOfflineActor(owner);
  await readOfflineSchedule(owner);
  mocks.rpc.mockClear();
});
afterEach(async () => {
  await clearOfflineSchedule();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  vi.clearAllMocks();
});
it("does not cache anything before explicit opt-in; fresh fetch stores only minimal confirmed teaching", async () => {
  expect(await readOfflineSchedule(owner)).toBeNull();
  expect(mocks.rpc).not.toHaveBeenCalled();
  const snapshot = await refreshOfflineSchedule(owner, ownerSession);
  expect(mocks.rpc.mock.calls[0][1].p_include_private).toBe(false);
  expect(Object.keys(snapshot.items[0]).sort()).toEqual([
    "ends_at",
    "starts_at",
    "time_zone",
    "title",
  ]);
  expect(JSON.stringify(await raw())).not.toContain("PRIVATE");
  expect(Date.parse(snapshot.expires_at) - Date.parse(snapshot.saved_at)).toBe(
    7 * 86400000,
  );
});
it("rejects private events rather than persisting them offline", async () => {
  response([{ ...event, kind: "private", title: "PRIVATE APPOINTMENT" }]);
  await expect(refreshOfflineSchedule(owner, ownerSession)).rejects.toThrow();
  expect(await readOfflineSchedule(owner)).toBeNull();
});
it("binds fresh export to the server-verified account, not an editable browser user id", async () => {
  mocks.getUser.mockResolvedValue({
    data: { user: { id: peer } },
    error: null,
  });
  await expect(refreshOfflineSchedule(owner, ownerSession)).rejects.toThrow(
    "offline_verified_identity_required",
  );
  expect(mocks.rpc).not.toHaveBeenCalled();
  expect(await raw()).toBeUndefined();
});
it("aborts and rejects late old-account HTTP data after an account switch", async () => {
  let finish: (value: unknown) => void = () => {};
  mocks.rpc.mockReturnValue({
    abortSignal: (signal: AbortSignal) => {
      mocks.signals.push(signal);
      return new Promise((resolve) => {
        finish = resolve;
      });
    },
  });
  const saving = refreshOfflineSchedule(owner, ownerSession);
  await vi.waitFor(() => expect(mocks.signals).toHaveLength(1));
  synchronizeOfflineActor(peer);
  finish({ data: [event], error: null });
  await expect(saving).rejects.toThrow();
  expect(mocks.signals[0].aborted).toBe(true);
  expect(await readOfflineSchedule(owner)).toBeNull();
  expect(await readOfflineSchedule(peer)).toBeNull();
  expect(await raw()).toBeUndefined();
});
it("clears on logout, preserves same-identity use and never exposes a foreign snapshot", async () => {
  await refreshOfflineSchedule(owner, ownerSession);
  synchronizeOfflineActor(owner);
  expect((await readOfflineSchedule(owner))?.items).toHaveLength(1);
  expect(await readOfflineSchedule(peer)).toBeNull();
  synchronizeOfflineActor(null);
  expect(await readOfflineSchedule(owner)).toBeNull();
  synchronizeOfflineActor(owner);
  expect(await readOfflineSchedule(owner)).toBeNull();
  expect(await raw()).toBeUndefined();
});
it("cannot load the schedule of a different assurance level or session for the same actor", async () => {
  const native = "f03078ee-adbb-4d4f-a5a3-aaf83d6dc285";
  const session = nativeSession(native, "aal2", "initial");
  synchronizeOfflineActor(owner, `${native}:aal2`);
  mocks.getSession.mockResolvedValue({ data: { session }, error: null });
  await refreshOfflineSchedule(owner, session);
  expect((await readOfflineSchedule(owner))?.items).toHaveLength(1);
  synchronizeOfflineActor(owner, `${native}:aal1`);
  expect(await readOfflineSchedule(owner)).toBeNull();
  expect(await raw()).toBeUndefined();
});

it("receives an invalidation in a cold signed-in tab before it sends its own clear", async () => {
  await refreshOfflineSchedule(owner, ownerSession);
  const writerChannel = BroadcastChannelFixture.latest;
  try {
    vi.resetModules();
    const reader = await import("./offline-store");
    reader.synchronizeOfflineActor(owner);
    expect((await reader.readOfflineSchedule(owner))?.items).toHaveLength(1);
    const receiver = BroadcastChannelFixture.latest;
    expect(receiver).toBeDefined();
    expect(receiver).not.toBe(writerChannel);
    expect(receiver?.messages).toEqual([]);
    const invalidate = vi.fn();
    const unsubscribe = reader.subscribeOfflineSchedule(invalidate);
    receiver?.emit("clear");
    unsubscribe();
    expect(invalidate).toHaveBeenCalledOnce();
    expect(await reader.readOfflineSchedule(owner)).toBeNull();
    expect(await raw()).toBeUndefined();
  } finally {
    BroadcastChannelFixture.latest = writerChannel;
  }
});

it("uses the same refreshed bearer for the SDK identity read and calendar export", async () => {
  const id = "f03078ee-adbb-4d4f-a5a3-aaf83d6dc285";
  synchronizeOfflineActor(owner, `${id}:aal2`);
  const refreshed = nativeSession(id, "aal2", "refreshed");
  mocks.getSession.mockResolvedValue({
    data: { session: refreshed },
    error: null,
  });
  await refreshOfflineSchedule(owner, nativeSession(id, "aal2", "initial"));
  expect(mocks.getUser).toHaveBeenCalledExactlyOnceWith(refreshed.access_token);
  expect(mocks.setHeader).toHaveBeenCalledExactlyOnceWith(
    "Authorization",
    `Bearer ${refreshed.access_token}`,
  );
  expect((await readOfflineSchedule(owner))?.items).toHaveLength(1);
});

it("discards confirmed facts when the native session changes before Auth notifies the tab", async () => {
  const id = "f03078ee-adbb-4d4f-a5a3-aaf83d6dc285";
  synchronizeOfflineActor(owner, `${id}:aal2`);
  const session = nativeSession(id, "aal2", "initial");
  mocks.getSession
    .mockResolvedValueOnce({ data: { session }, error: null })
    .mockResolvedValueOnce({
      data: { session: nativeSession(peer, "aal2", "new-login") },
      error: null,
    });
  await expect(refreshOfflineSchedule(owner, session)).rejects.toThrow();
  expect(mocks.setHeader).toHaveBeenCalledExactlyOnceWith(
    "Authorization",
    `Bearer ${session.access_token}`,
  );
  expect(await raw()).toBeUndefined();
});
it("expiry makes the snapshot unreadable and removes its stored data", async () => {
  await refreshOfflineSchedule(owner, ownerSession);
  expect(
    await readOfflineSchedule(owner, Date.now() + 8 * 86400000),
  ).toBeNull();
  expect(await raw()).toBeUndefined();
});
it("does not clear a fresh save queued while an expired snapshot is being read", async () => {
  const expired = await refreshOfflineSchedule(owner, ownerSession);
  const reading = readOfflineSchedule(owner, Date.parse(expired.expires_at));
  response([{ ...event, title: "Refreshed fictional session" }]);
  const saving = refreshOfflineSchedule(owner, ownerSession);
  expect(await reading).toBeNull();
  const fresh = await saving;
  expect(await readOfflineSchedule(owner)).toEqual(fresh);
  expect(fresh.items[0].title).toBe("Refreshed fictional session");
});
it("explicit deletion cancels an in-flight opt-in and prevents its late write", async () => {
  let finish: (value: unknown) => void = () => {};
  mocks.rpc.mockReturnValue({
    abortSignal: (signal: AbortSignal) => {
      mocks.signals.push(signal);
      return new Promise((resolve) => {
        finish = resolve;
      });
    },
  });
  const saving = refreshOfflineSchedule(owner, ownerSession);
  await vi.waitFor(() => expect(mocks.signals).toHaveLength(1));
  await clearOfflineSchedule();
  finish({ data: [event], error: null });
  await expect(saving).rejects.toThrow();
  expect(await raw()).toBeUndefined();
});
it("clears other open tabs without broadcasting private schedule data", async () => {
  await refreshOfflineSchedule(owner, ownerSession);
  const channel = BroadcastChannelFixture.latest;
  expect(channel).toBeDefined();
  channel?.emit("clear");
  await vi.waitFor(async () => expect(await raw()).toBeUndefined());
  expect(await readOfflineSchedule(owner)).toBeNull();
  expect(channel?.messages.every((message) => message === "clear")).toBe(true);
});
it("cancels a delayed refresh when another tab clears the offline schedule", async () => {
  let finish: (value: unknown) => void = () => {};
  mocks.rpc.mockReturnValue({
    abortSignal: (signal: AbortSignal) => {
      mocks.signals.push(signal);
      return new Promise((resolve) => {
        finish = resolve;
      });
    },
  });
  const saving = refreshOfflineSchedule(owner, ownerSession);
  await vi.waitFor(() => expect(mocks.signals).toHaveLength(1));
  BroadcastChannelFixture.latest?.emit("clear");
  expect(mocks.signals[0].aborted).toBe(true);
  finish({ data: [event], error: null });
  await expect(saving).rejects.toThrow();
  expect(await raw()).toBeUndefined();
});
it("checks generation inside a late IDB open callback before creating a write transaction", async () => {
  const original = indexedDB.open.bind(indexedDB);
  let release: () => void = () => {};
  let opened: () => void = () => {};
  const held = new Promise<void>((resolve) => {
    opened = resolve;
  });
  const spy = vi
    .spyOn(indexedDB, "open")
    .mockImplementation((name, version) => {
      const request = original(name, version);
      const facade = {
        get result() {
          return request.result;
        },
        set onupgradeneeded(
          handler: ((event: IDBVersionChangeEvent) => void) | null,
        ) {
          request.onupgradeneeded = handler;
        },
        set onerror(handler: ((event: Event) => void) | null) {
          request.onerror = handler;
        },
        set onsuccess(handler: ((event: Event) => void) | null) {
          request.onsuccess = (event) => {
            spy.mockRestore();
            release = () => handler?.(event);
            opened();
          };
        },
      };
      return facade as unknown as IDBOpenDBRequest;
    });
  const saving = refreshOfflineSchedule(owner, ownerSession);
  await held;
  synchronizeOfflineActor(peer);
  release();
  await expect(saving).rejects.toThrow();
  expect(await readOfflineSchedule(peer)).toBeNull();
  expect(await raw()).toBeUndefined();
});
it("refuses offline refresh even when a valid snapshot already exists", async () => {
  await refreshOfflineSchedule(owner, ownerSession);
  mocks.online = false;
  await expect(refreshOfflineSchedule(owner, ownerSession)).rejects.toThrow(
    "offline",
  );
  expect((await readOfflineSchedule(owner))?.items).toHaveLength(1);
});
