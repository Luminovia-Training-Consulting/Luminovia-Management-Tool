import { QueryClient } from "@tanstack/react-query";
import { afterEach, expect, it, vi } from "vitest";
import { personContactQuery, saveContactVisibility } from "./contact-api";
import { avatarQuery } from "./avatar-api";
import { profileCoursesQuery } from "../people/api";
const rpc = vi.hoisted(() => vi.fn());
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc }) }));
vi.mock("../../lib/online", () => ({ requireOnline: vi.fn() }));
const client = new QueryClient();
afterEach(() => {
  client.clear();
  rpc.mockReset();
});
const result = (status: number, code = "", data: unknown = null) => ({
  abortSignal: async () => ({
    data,
    status,
    error: status >= 400 ? { code } : null,
  }),
});
it("retries a short contact outage once, preserving the target and parsing the response", async () => {
  const contact = { email: null, phone: null };
  rpc
    .mockReturnValueOnce(result(503))
    .mockReturnValueOnce(result(200, "", contact));
  await expect(
    client.fetchQuery(personContactQuery("viewer", "target")),
  ).resolves.toEqual(contact);
  expect(rpc.mock.calls).toEqual(
    Array(2).fill(["person_contact", { p_user_id: "target" }]),
  );
});
it.each([
  [403, "portal_busy", 1],
  [503, "42501", 1],
  [401, "", 1],
  [429, "", 1],
  [503, "", 2],
  [503, "portal_busy", 2],
] as const)("bounds retries for contact %s %s", async (status, code, count) => {
  rpc.mockReturnValue(result(status, code));
  await expect(
    client.fetchQuery({
      ...personContactQuery("viewer", "target"),
      retryDelay: 0,
    }),
  ).rejects.toBeDefined();
  expect(rpc).toHaveBeenCalledTimes(count);
});
it("shares two slots and prioritizes contact over queued avatars", async () => {
  const releases: Array<() => void> = [];
  rpc.mockImplementation((name: string) => ({
    abortSignal: () =>
      new Promise((resolve) =>
        releases.push(() =>
          resolve({
            error: null,
            data:
              name === "person_contact" ? { email: null, phone: null } : null,
          }),
        ),
      ),
  }));
  const pending = Promise.all([
    client.fetchQuery(avatarQuery("viewer", "a")),
    client.fetchQuery(profileCoursesQuery("viewer", "b")),
    client.fetchQuery(avatarQuery("viewer", "c")),
    client.fetchQuery(personContactQuery("viewer", "d")),
  ]);
  await vi.waitFor(() => expect(rpc).toHaveBeenCalledTimes(2));
  releases.shift()!();
  await vi.waitFor(() => expect(rpc).toHaveBeenCalledTimes(3));
  expect(rpc.mock.calls[2][0]).toBe("person_contact");
  releases.shift()!();
  await vi.waitFor(() => expect(rpc).toHaveBeenCalledTimes(4));
  releases.forEach((release) => release());
  await pending;
});
it("never retries a contact preference write", async () => {
  rpc.mockResolvedValue({ status: 503, error: { code: "portal_busy" } });
  await expect(
    saveContactVisibility({
      email_visible: false,
      phone_visible: false,
      version: 1,
    }),
  ).rejects.toMatchObject({ code: "portal_busy" });
  expect(rpc).toHaveBeenCalledOnce();
});
