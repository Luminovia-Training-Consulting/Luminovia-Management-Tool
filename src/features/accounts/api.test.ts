/** Exercise account facade error decoding and the initiating deletion session. */
import { FunctionsHttpError, type Session } from "@supabase/supabase-js";
import { afterEach, expect, it, vi } from "vitest";
import { accountRequest } from "./api";

const fake = vi.hoisted(() => ({ invoke: vi.fn(), getSession: vi.fn() }));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    functions: { invoke: fake.invoke },
    auth: { getSession: fake.getSession },
  }),
}));

afterEach(() => vi.clearAllMocks());

it("preserves the server's in-progress account status for a safe same-key retry", async () => {
  fake.invoke.mockResolvedValue({
    data: null,
    error: new FunctionsHttpError(
      new Response(JSON.stringify({ status: "in_progress" }), {
        status: 409,
        headers: { "content-type": "application/json" },
      }),
    ),
  });

  await expect(accountRequest("users", "POST", {})).rejects.toThrow(
    "creation_in_progress",
  );
});

it("uses the current token of the initiating session for deletion confirmation", async () => {
  const token = (marker: string) =>
    `test.${btoa(
      JSON.stringify({
        session_id: "10000000-0000-4000-8000-000000000001",
        aal: "aal1",
        marker,
      }),
    )}.fixture`;
  const starting = {
    user: { id: "actor" },
    access_token: token("original"),
  } as Session;
  const refreshed = { ...starting, access_token: token("refreshed") };
  fake.getSession
    .mockResolvedValueOnce({ data: { session: refreshed }, error: null })
    .mockResolvedValueOnce({
      data: { session: { ...refreshed, user: { id: "different actor" } } },
      error: null,
    });
  fake.invoke.mockResolvedValue({ data: { status: "completed" }, error: null });
  const body = { plan_id: "fixture-plan" };

  await expect(
    accountRequest("deletions/confirm", "POST", body, undefined, starting),
  ).resolves.toEqual({ status: "completed" });
  expect(fake.invoke).toHaveBeenCalledWith("accounts/v1/deletions/confirm", {
    method: "POST",
    body,
    headers: { Authorization: `Bearer ${refreshed.access_token}` },
  });
  await expect(
    accountRequest("deletions/confirm", "POST", body, undefined, starting),
  ).rejects.toThrow("account_changed");
  expect(fake.invoke).toHaveBeenCalledTimes(1);
});
