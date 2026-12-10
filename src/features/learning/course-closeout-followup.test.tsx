/** Exercise the pause at the shared closeout and training escalation entry point. */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { afterEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import { CourseCloseoutFollowupRoute } from "./course-closeout-followup";

const state = vi.hoisted(() => ({ rpc: vi.fn() }));
vi.mock("./platform-lms-access", () => ({
  useInternalLmsAvailabilityQuery: () => ({ data: false }),
}));
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc: state.rpc }) }));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: "fixture-manager" } } }),
}));

const task = "32561f3d-af00-4779-bbef-ba75504d263b";
const course = "32561f3d-af00-4779-bbef-ba75504d263a";

function mount(query = "") {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: 0 } },
  });
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[`/workbench${query}`]}>
        <CourseCloseoutFollowupRoute />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

afterEach(() => {
  cleanup();
  state.rpc.mockReset();
});

it.each(["", `?task=${task}`, "?escalation=invalid"])(
  "blocks a paused LMS closeout entry without requesting its records at %s",
  async (query) => {
    await i18n.changeLanguage("en");
    mount(query);
    expect(
      screen.getByRole("heading", { name: i18n.t("notFound") }),
    ).toBeVisible();
    expect(state.rpc).not.toHaveBeenCalled();
  },
);

it("still opens an authorised operational training escalation when the LMS is off", async () => {
  await i18n.changeLanguage("en");
  state.rpc.mockReturnValue({
    abortSignal: vi.fn().mockResolvedValue({
      data: {
        course_run_id: course,
        title: "Fictional operational escalation",
        description: "An operational task",
        state: "open",
        due_at: null,
        time_zone: "Europe/Berlin",
        version: 1,
        can_update: false,
      },
      error: null,
    }),
  });
  mount(`?escalation=${task}`);
  expect(
    await screen.findByRole("heading", {
      name: "Fictional operational escalation",
    }),
  ).toBeVisible();
  expect(state.rpc).toHaveBeenCalledExactlyOnceWith(
    "training_escalation_detail",
    { p_task_id: task },
    { get: true },
  );
});
