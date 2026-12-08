/** Test native password dispatch with controlled sessions and a fictional Auth receipt. */
import type { Session } from "@supabase/supabase-js";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { saveNativePassword } from "./password-api";

const fake = vi.hoisted(() => ({ getSession: vi.fn(), fetch: vi.fn() }));
vi.mock("../../lib/supabase", () => ({
  db: () => ({ auth: { getSession: fake.getSession } }),
}));

const actor = "51125d97-cd1f-44a6-a5c6-3988cffea101";
const nativeId = "51125d97-cd1f-44a6-a5c6-3988cffea102";
const anotherId = "51125d97-cd1f-44a6-a5c6-3988cffea103";

function session(id: string, revision: string, aal = "aal2"): Session {
  const claims = btoa(JSON.stringify({ session_id: id, aal }));
  return {
    access_token: `fictional.${claims}.${revision}`,
    refresh_token: "unused-fictional-refresh-token",
    expires_in: 3600,
    token_type: "bearer",
    user: {
      id: actor,
      aud: "authenticated",
      app_metadata: {},
      user_metadata: {},
      created_at: "2026-12-08T00:00:00Z",
    },
  };
}

const expected = session(nativeId, "initial");
const refreshed = session(nativeId, "refreshed");

beforeEach(() => {
  vi.stubEnv("VITE_SUPABASE_URL", "https://portal.example.invalid/backend/");
  vi.stubEnv("VITE_SUPABASE_PUBLISHABLE_KEY", "fictional-public-key");
  vi.stubGlobal("fetch", fake.fetch);
  fake.getSession.mockReset().mockResolvedValue({
    data: { session: refreshed },
    error: null,
  });
  fake.fetch
    .mockReset()
    .mockImplementation(() => Promise.resolve(Response.json({ id: actor })));
});
afterEach(() => {
  vi.unstubAllEnvs();
  vi.unstubAllGlobals();
});

it("uses the current token from the initiating native session on the protected Auth endpoint", async () => {
  await expect(
    saveNativePassword(expected, "Fictional#Password42"),
  ).resolves.toBeUndefined();
  expect(fake.fetch).toHaveBeenCalledExactlyOnceWith(
    "https://portal.example.invalid/backend/auth/v1/user",
    expect.objectContaining({
      method: "PUT",
      headers: {
        apikey: "fictional-public-key",
        Authorization: `Bearer ${refreshed.access_token}`,
        "Content-Type": "application/json",
      },
      body: JSON.stringify({ password: "Fictional#Password42" }),
      credentials: "omit",
      cache: "no-store",
      redirect: "error",
    }),
  );
});

it.each([
  ["local sign-out", null],
  ["another login of the same actor", session(anotherId, "new")],
  ["lower assurance", session(nativeId, "reduced", "aal1")],
] as const)("discards a successful Auth response after %s", async (_, next) => {
  fake.fetch.mockImplementationOnce(async () => {
    fake.getSession.mockResolvedValue({ data: { session: next }, error: null });
    return Response.json({ id: actor });
  });
  await expect(
    saveNativePassword(expected, "Fictional#Password42"),
  ).rejects.toThrow("account_changed");
  expect(fake.fetch).toHaveBeenCalledTimes(1);
});

it("rejects a stale password form before dispatch and rejects an unconfirmed user receipt", async () => {
  fake.getSession.mockResolvedValueOnce({
    data: { session: session(anotherId, "new") },
    error: null,
  });
  await expect(
    saveNativePassword(expected, "Fictional#Password42"),
  ).rejects.toThrow("account_changed");
  expect(fake.fetch).not.toHaveBeenCalled();

  fake.fetch.mockResolvedValueOnce(Response.json({ id: anotherId }));
  await expect(
    saveNativePassword(expected, "Fictional#Password42"),
  ).rejects.toThrow("password_change_unconfirmed");
});
