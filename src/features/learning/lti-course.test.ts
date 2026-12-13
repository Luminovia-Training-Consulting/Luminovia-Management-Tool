// @vitest-environment node
import { expect, it, vi } from "vitest";
import { ltiSessionMatches, withLtiSession } from "./lti-session";

function session(user: string, sessionId: string) {
  const payload = btoa(JSON.stringify({ session_id: sessionId, aal: "aal1" }));
  return {
    user: { id: user },
    access_token: `header.${payload}.signature`,
  };
}

it("keeps an LTI handoff bound to the same user and Auth session", () => {
  const original = session(
    "fictional-lecturer",
    "11111111-1111-4111-8111-111111111111",
  );
  expect(ltiSessionMatches(original, original)).toBe(true);
  expect(
    ltiSessionMatches(
      original,
      session("fictional-other", "11111111-1111-4111-8111-111111111111"),
    ),
  ).toBe(false);
  expect(
    ltiSessionMatches(
      original,
      session("fictional-lecturer", "22222222-2222-4222-8222-222222222222"),
    ),
  ).toBe(false);
  expect(ltiSessionMatches(original, null)).toBe(false);
});

it("fails closed for tokens without a validated session boundary", () => {
  const unbound = {
    user: { id: "fictional-lecturer" },
    access_token: "invalid",
  };
  expect(ltiSessionMatches(unbound, unbound)).toBe(false);
});

it("does not consume a one-time LTI handoff after the account session changes", async () => {
  const expected = session(
    "fictional-lecturer",
    "11111111-1111-4111-8111-111111111111",
  );
  const consume = vi.fn(async () => "signed response");
  await expect(
    withLtiSession(
      expected,
      async () =>
        session("fictional-other", "22222222-2222-4222-8222-222222222222"),
      consume,
    ),
  ).rejects.toThrow("lti_session");
  expect(consume).not.toHaveBeenCalled();
});
