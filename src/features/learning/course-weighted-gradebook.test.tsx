/** Exercise independent course and participant reads with fictional grade data. */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import type { CourseWorkspace } from "./api";
import { CourseWeightedGradebook } from "./course-weighted-gradebook";
import type { WeightedGradebook } from "./weighted-gradebook-schema";

const rpc = vi.hoisted(() => vi.fn());
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc }) }));

const run = "86ac2500-0000-4000-8000-000000000001";
const manager = "86ac2501-0000-4000-8000-000000000002";
const removed = "86ac2502-0000-4000-8000-000000000003";
const learner = "86ac2503-0000-4000-8000-000000000004";
const date = "2030-10-12T10:00:00Z";
const clients: QueryClient[] = [];
const policy: NonNullable<WeightedGradebook["policy"]> = {
  threshold: 60,
  version: 1,
  created_at: date,
  missing_required: "block",
  separate_reviewer: false,
  items: [{ key: "quiz", label: null, weight: 100, treatment: "required" }],
};
const base: WeightedGradebook = {
  policy,
  can_manage: true,
  sources: [{ key: "quiz", label: null }],
  preview: null,
  fingerprint: null,
  review: null,
  exemptions: {},
  latest_release: 0,
  history: [],
  next_before: null,
};
const result: NonNullable<WeightedGradebook["preview"]> = {
  policy_version: 1,
  threshold: 60,
  missing_required: "block",
  percent: 92,
  passed: true,
  components: [
    {
      key: "quiz",
      label: null,
      weight: 100,
      treatment: "required",
      status: "graded",
      score: 92,
    },
  ],
};

function person(user_id: string): CourseWorkspace["roster"][number] {
  return {
    user_id,
    name: "Fictional participant",
    status: "enrolled",
    sessions: [],
    completion_id: null,
  };
}

function fixture(role: "staff" | "learner" = "staff") {
  const client = new QueryClient();
  clients.push(client);
  const staff = role === "staff";
  const actor = staff ? manager : learner;
  const view = (
    roster: CourseWorkspace["roster"] = [person(removed), person(learner)],
  ) => (
    <QueryClientProvider client={client}>
      <CourseWeightedGradebook
        actor={actor}
        course={{
          id: run,
          access: {
            staff,
            manager: staff,
            teacher: false,
            learner: !staff,
            client: false,
            lms_enabled: true,
          },
          roster,
        }}
      />
    </QueryClientProvider>
  );
  return view;
}

function read(data: WeightedGradebook | null, error: unknown = null) {
  return { abortSignal: async () => ({ data, error }) };
}

beforeEach(async () => {
  await i18n.changeLanguage("en");
  rpc.mockReset();
});

afterEach(() => {
  cleanup();
  for (const client of clients.splice(0)) client.clear();
});

it("keeps the picker and policy after a denied participant read, and clears a later revoked selection", async () => {
  rpc.mockImplementation((_name, { p_user_id }) => {
    if (p_user_id === removed) return read(null, { code: "42501" });
    if (p_user_id === learner)
      return read({ ...base, preview: result, fingerprint: "a".repeat(64) });
    return read(base);
  });
  const user = userEvent.setup();
  const view = fixture();
  const rendered = render(view());
  const pick = await screen.findByRole("combobox", { name: "Participant" });
  expect(
    within(pick).getByRole("option", {
      name: "Fictional participant · 86ac2502",
    }),
  ).toHaveValue(removed);
  expect(
    within(pick).getByRole("option", {
      name: "Fictional participant · 86ac2503",
    }),
  ).toHaveValue(learner);
  await user.selectOptions(pick, removed);
  expect(
    await screen.findByText(/^The selected participant is no longer available/),
  ).toBeVisible();
  expect(
    screen.getByRole("button", { name: "Edit grading policy" }),
  ).toBeVisible();
  expect(pick).toBeEnabled();

  await user.selectOptions(pick, learner);
  const preview = await screen.findByRole("region", {
    name: "Course grade preview",
  });
  expect(within(preview).getByRole("status")).toHaveTextContent("92% · Passed");
  expect(rpc.mock.calls).toEqual([
    [
      "course_weighted_gradebook",
      { p_run_id: run, p_user_id: null, p_before_revision: null },
    ],
    [
      "course_weighted_gradebook",
      { p_run_id: run, p_user_id: removed, p_before_revision: null },
    ],
    [
      "course_weighted_gradebook",
      { p_run_id: run, p_user_id: learner, p_before_revision: null },
    ],
  ]);

  rendered.rerender(view([person(removed)]));
  expect(pick).toHaveValue("");
  expect(
    screen.queryByRole("region", { name: "Course grade preview" }),
  ).not.toBeInTheDocument();
  expect(rpc).toHaveBeenCalledTimes(3);
});

it("loads only the own released history for a learner even with an unexpected roster", async () => {
  rpc.mockImplementation(() =>
    read({
      ...base,
      policy: null,
      sources: [],
      can_manage: false,
      latest_release: 1,
      history: [{ revision: 1, released_at: date, result, reason: null }],
    }),
  );
  const view = fixture("learner");
  render(view());
  const history = await screen.findByRole("region", {
    name: "Course grade release history",
  });
  expect(within(history).getByRole("status")).toHaveTextContent("92% · Passed");
  expect(
    screen.queryByRole("region", { name: "Course grade preview" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("combobox", { name: "Participant" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "Edit grading policy" }),
  ).not.toBeInTheDocument();
  expect(rpc).toHaveBeenCalledExactlyOnceWith("course_weighted_gradebook", {
    p_run_id: run,
    p_user_id: null,
    p_before_revision: null,
  });
});

it("retains the policy draft when the server receipt does not identify its next revision", async () => {
  rpc.mockImplementation((name: string) => {
    if (name === "course_weighted_gradebook_command")
      return { data: { version: 4 }, error: null };
    return read(base);
  });
  const user = userEvent.setup();
  render(fixture()());
  await user.click(
    await screen.findByRole("button", { name: "Edit grading policy" }),
  );
  const threshold = screen.getByRole("spinbutton", {
    name: "Pass threshold (%)",
  });
  await user.clear(threshold);
  await user.type(threshold, "75");
  await user.click(
    screen.getByRole("button", { name: "Save new policy revision" }),
  );
  expect(
    await screen.findByText("The grading change could not be saved."),
  ).toBeVisible();
  expect(threshold).toHaveValue(75);
  expect(
    rpc.mock.calls.filter(([name]) => name === "course_weighted_gradebook"),
  ).toHaveLength(1);
  expect(rpc).toHaveBeenCalledWith(
    "course_weighted_gradebook_command",
    expect.objectContaining({
      p_run_id: run,
      p_expected_policy: 1,
      p_action: "policy",
    }),
  );
});
