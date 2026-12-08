/** Check the session and transport binding for a fictional SCORM progress write. */
import type { Session } from "@supabase/supabase-js";
import { beforeEach, expect, it, vi } from "vitest";
import { saveCourseScormRuntime } from "./api";

const transport = vi.hoisted(() => ({
  getSession: vi.fn(),
  rpc: vi.fn(),
  setHeader: vi.fn(),
  abortSignal: vi.fn(),
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    auth: { getSession: transport.getSession },
    rpc: transport.rpc,
  }),
}));

const sessionId = "e699e307-f798-476c-a5c5-c28afe4d0001";
const otherSessionId = "e699e307-f798-476c-a5c5-c28afe4d0002";

function learnerSession(nativeId: string, tokenRevision: string): Session {
  const claims = btoa(JSON.stringify({ session_id: nativeId, aal: "aal1" }));
  return {
    access_token: `fictional.${claims}.${tokenRevision}`,
    refresh_token: "fictional-refresh-token",
    expires_in: 3600,
    token_type: "bearer",
    user: {
      id: "e699e307-f798-476c-a5c5-c28afe4d0003",
      aud: "authenticated",
      app_metadata: {},
      user_metadata: {},
      created_at: "2026-12-08T00:00:00Z",
    },
  };
}

const input = {
  p_run_id: "fictional-course",
  p_version_id: "fictional-version",
  p_item_id: "fictional-lesson",
  p_session_id: "fictional-lesson-launch",
  p_expected_revision: 3,
  p_cmi: {
    "cmi.core.lesson_status": "incomplete",
    "cmi.core.lesson_location": "Page 2",
    "cmi.suspend_data": "Fictional progress",
    "cmi.core.score.raw": "",
    "cmi.core.score.min": "",
    "cmi.core.score.max": "",
    "cmi.core.exit": "suspend",
    "cmi.core.session_time": "00:00:02.03",
  },
} satisfies Parameters<typeof saveCourseScormRuntime>[1];

beforeEach(() => {
  vi.resetAllMocks();
  transport.rpc.mockReturnValue({ setHeader: transport.setHeader });
  transport.setHeader.mockReturnValue({ abortSignal: transport.abortSignal });
  transport.abortSignal.mockResolvedValue({ data: 4, error: null });
});

it("pins the refreshed token from the originating learner session to its progress write", async () => {
  const launched = learnerSession(sessionId, "initial");
  const refreshed = learnerSession(sessionId, "refreshed");
  const { signal } = new AbortController();
  transport.getSession.mockResolvedValue({
    data: { session: refreshed },
    error: null,
  });

  await expect(saveCourseScormRuntime(launched, input, signal)).resolves.toBe(
    4,
  );
  expect(transport.rpc).toHaveBeenCalledWith(
    "save_course_scorm_runtime",
    input,
  );
  expect(transport.setHeader).toHaveBeenCalledExactlyOnceWith(
    "Authorization",
    `Bearer ${refreshed.access_token}`,
  );
  expect(transport.abortSignal).toHaveBeenCalledExactlyOnceWith(signal);
});

it("discards queued lesson progress after the same learner starts another native session", async () => {
  transport.getSession.mockResolvedValue({
    data: { session: learnerSession(otherSessionId, "new") },
    error: null,
  });

  await expect(
    saveCourseScormRuntime(
      learnerSession(sessionId, "initial"),
      input,
      new AbortController().signal,
    ),
  ).rejects.toThrow("SCORM learner changed");
  expect(transport.rpc).not.toHaveBeenCalled();
});
