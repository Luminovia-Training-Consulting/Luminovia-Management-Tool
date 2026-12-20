import { afterEach, expect, it, vi } from "vitest";
import { directoryExpertise } from "./session-directory";
const fixture = vi.hoisted(() => ({ rpc: vi.fn(), from: vi.fn() }));
vi.mock("./supabase", () => ({ db: () => fixture }));
const read = () => directoryExpertise("teacher", new AbortController().signal);
const page = Array.from({ length: 500 }, (_, index) => ({
  user_id: "teacher",
  topic_id: String(1000 + index),
  verified: false,
  valid_until: null,
}));
const rest = () =>
  Object.assign(
    Promise.resolve({
      data: null,
      error: { code: "PGRST202", message: "session_directory missing" },
    }),
    { abortSignal: vi.fn() },
  );
afterEach(() => {
  vi.resetAllMocks();
  vi.unstubAllEnvs();
});
it("keeps all topics after a full compatibility page, using the last topic and the same user", async () => {
  vi.stubEnv("PORTAL_STORAGE_ONLY", "");
  fixture.rpc.mockImplementation(rest);
  const extra = { ...page[0], topic_id: "1500" };
  const query = {
    select: vi.fn().mockReturnThis(),
    eq: vi.fn().mockReturnThis(),
    order: vi.fn().mockReturnThis(),
    limit: vi.fn().mockReturnThis(),
    gt: vi.fn().mockReturnThis(),
    abortSignal: vi
      .fn()
      .mockResolvedValueOnce({ data: page, error: null })
      .mockResolvedValueOnce({ data: [extra], error: null }),
  };
  fixture.from.mockReturnValue(query);
  expect(await read()).toEqual([...page, extra]);
  expect(query.eq.mock.calls).toEqual([
    ["user_id", "teacher"],
    ["user_id", "teacher"],
  ]);
  expect(query.gt).toHaveBeenCalledWith("topic_id", "1499");
  expect(query.order).toHaveBeenCalledWith("topic_id");
  expect(fixture.rpc).toHaveBeenCalledTimes(1);
});
it("rejects foreign topics rather than showing them or retrying under another scope", async () => {
  fixture.rpc.mockReturnValue(
    Object.assign(
      Promise.resolve({
        data: [{ ...page[0], user_id: "other" }],
        error: null,
      }),
      { abortSignal: vi.fn() },
    ),
  );
  await expect(read()).rejects.toThrow("invalid_directory_page");
  expect(fixture.from).not.toHaveBeenCalled();
});
