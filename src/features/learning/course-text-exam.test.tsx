/** Native exam state, disclosure and read-only policies at the component boundary. */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import { textExamCommand, type TextExamState } from "./course-text-exam-schema";
import { CourseTextExam } from "./course-text-exam";

const fake = vi.hoisted(() => ({ rpc: vi.fn(), online: true }));
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc: fake.rpc }) }));
vi.mock("../../lib/online", () => ({
  requireOnline: vi.fn(),
  useOnline: () => fake.online,
}));

const run = "8d28ce3a-8240-4c00-a0d0-9676be0fe4bf";
const now = "2026-11-26T04:45:00+00:00";
const beforeOpening: TextExamState = {
  now,
  staff: false,
  can_write: true,
  can_author: false,
  head_revision: null,
  versions: [{ revision: 1, title: "Network exam", published_at: now }],
  exam: {
    revision: 1,
    title: "Network exam",
    opens_at: "2026-11-26T05:00:00+00:00",
    closes_at: "2026-11-26T06:00:00+00:00",
    deadline: "2026-11-26T06:00:00+00:00",
    pass_percent: 70,
    published_at: now,
    questions: null,
  },
  submissions: [],
  has_more: false,
  attempt: null,
  review: null,
};

function openExam(actor = "learner", mode?: "review" | "full") {
  const client = new QueryClient();
  render(
    <QueryClientProvider client={client}>
      <CourseTextExam
        actor={actor}
        course={run}
        zone="Australia/Brisbane"
        mode={mode}
      />
    </QueryClientProvider>,
  );
  expect(fake.rpc).not.toHaveBeenCalled();
  const details = screen.getByText("Text exam").closest("details");
  if (!details) throw new Error("Missing exam disclosure");
  details.open = true;
  fireEvent(details, new Event("toggle"));
  return client;
}

function backend(data: TextExamState) {
  fake.rpc.mockImplementation(() => ({
    abortSignal: async () => ({ data, error: null }),
  }));
}

const firstCandidate = "ff01df5a-7ac6-4e20-9983-3556ab85a1e2";
const secondCandidate = "b333fda2-479a-42d7-9136-42bb9a73768c";
const submittedAt = "2026-11-26T05:30:00+00:00";
const reviewPaper: TextExamState = {
  ...beforeOpening,
  now: "2026-11-26T07:00:00+00:00",
  staff: true,
  head_revision: 1,
  exam: {
    ...beforeOpening.exam!,
    questions: [
      { prompt: "Describe the default route.", max_points: 10 },
      { prompt: "Explain route priority.", max_points: 10 },
    ],
  },
  submissions: [
    {
      learner_id: firstCandidate,
      name: "Learner A",
      submitted_at: submittedAt,
      review_state: "draft",
    },
    {
      learner_id: secondCandidate,
      name: "Learner B",
      submitted_at: submittedAt,
      review_state: "ungraded",
    },
  ],
};

function reviewSnapshot(
  revision: number,
  points: number[],
  feedback = "",
): NonNullable<TextExamState["review"]> {
  const score = points.reduce((total, point) => total + point, 0);
  return {
    revision,
    points,
    feedback,
    released_at: null,
    score,
    max_points: 20,
    passed: score >= 14,
  };
}

/** Model only the exact learner projection the server would return on each read. */
function markExam(
  initial: NonNullable<TextExamState["review"]>,
  mode: "review" | "full" = "review",
) {
  const current = { review: initial, error: undefined as unknown };
  fake.rpc.mockImplementation((name: string, args: Record<string, unknown>) => {
    if (name === "course_text_exam_action") {
      const { points, feedback } = args.p_payload as {
        points: number[];
        feedback: string;
      };
      current.review = reviewSnapshot(
        current.review.revision + 1,
        points,
        feedback,
      );
      return Promise.resolve({ data: current.review.revision, error: null });
    }
    const learner = args.p_learner_id;
    const data = {
      ...reviewPaper,
      can_author: mode === "full",
      attempt: learner
        ? {
            revision: 1,
            answers: [
              learner === firstCandidate ? "First response" : "Second response",
              "Priority response",
            ],
            submitted_at: submittedAt,
          }
        : null,
      review: learner === firstCandidate ? current.review : null,
    };
    return { abortSignal: async () => ({ data, error: current.error }) };
  });
  const client = openExam("grader", mode);
  const refresh = () =>
    client.invalidateQueries({ queryKey: ["course-text-exam", "grader", run] });
  return { current, refresh };
}

async function selectFirstReview() {
  const picker = await screen.findByRole("combobox", {
    name: "Select a submission for review",
  });
  fireEvent.change(picker, { target: { value: firstCandidate } });
  return screen.findByRole("spinbutton", { name: "Points for question 1" });
}

beforeEach(async () => {
  fake.rpc.mockReset();
  fake.online = true;
  await i18n.changeLanguage("en");
});
afterEach(cleanup);

it("fetches on disclosure, shows the course zone and keeps unopened questions private", async () => {
  backend(beforeOpening);
  openExam();
  expect(
    await screen.findByText("Questions are available when the exam opens."),
  ).toBeVisible();
  expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
  expect(screen.queryByRole("timer")).not.toBeInTheDocument();
  expect(screen.getByText(/3:00 PM/)).toBeVisible();
  expect(fake.rpc).toHaveBeenCalledWith("course_text_exam", {
    p_run_id: run,
    p_revision: null,
    p_learner_id: null,
    p_offset: 0,
  });
});

it("refreshes the learner's released result as they enter and revisit the results section", async () => {
  const submitted: TextExamState = {
    ...beforeOpening,
    attempt: {
      revision: 1,
      answers: ["Fictional answer"],
      submitted_at: submittedAt,
    },
  };
  const client = new QueryClient({
    defaultOptions: { queries: { staleTime: 15_000 } },
  });
  // The learner's setup pane cached the exam before the grader released the result.
  client.setQueryData(
    ["course-text-exam", "learner", run, null, null, 0],
    submitted,
  );
  backend({
    ...submitted,
    review: {
      ...reviewSnapshot(1, [20]),
      released_at: "2026-11-26T07:00:00+00:00",
    },
  });
  const results = (active: boolean) => (
    <QueryClientProvider client={client}>
      <CourseTextExam
        actor="learner"
        course={run}
        zone="Australia/Brisbane"
        mode="review"
        description="Released points and feedback"
        initiallyOpen
        active={active}
      />
    </QueryClientProvider>
  );
  const { rerender } = render(results(true));
  expect(await screen.findByText("Passed · 20 out of 20 points")).toBeVisible();
  rerender(results(false));
  backend({
    ...submitted,
    review: {
      ...reviewSnapshot(2, [19]),
      released_at: "2026-11-26T07:05:00+00:00",
    },
  });
  expect(fake.rpc).toHaveBeenCalledTimes(1);
  rerender(results(true));
  expect(await screen.findByText("Passed · 19 out of 20 points")).toBeVisible();
  expect(fake.rpc).toHaveBeenCalledTimes(2);
});

it("opens a released sitting directly without fetching the newest sitting", async () => {
  backend({
    ...beforeOpening,
    versions: [
      ...beforeOpening.versions,
      { revision: 2, title: "Later sitting", published_at: now },
    ],
    review: {
      ...reviewSnapshot(2, [17], "Released feedback for the earlier sitting"),
      released_at: now,
    },
  });
  const client = new QueryClient();
  render(
    <QueryClientProvider client={client}>
      <CourseTextExam
        actor="learner"
        course={run}
        zone="Australia/Brisbane"
        mode="review"
        initialRevision={1}
        initiallyOpen
      />
    </QueryClientProvider>,
  );
  expect(
    await screen.findByText("Released feedback for the earlier sitting"),
  ).toBeVisible();
  expect(fake.rpc).toHaveBeenCalledExactlyOnceWith("course_text_exam", {
    p_run_id: run,
    p_revision: 1,
    p_learner_id: null,
    p_offset: 0,
  });
});

it("allows reading an active exam during licence grace and disables editing", async () => {
  backend({
    ...beforeOpening,
    now: "2026-11-26T05:15:00+00:00",
    can_write: false,
    exam: {
      ...beforeOpening.exam!,
      questions: [{ prompt: "Describe the default route.", max_points: 10 }],
    },
  });
  openExam();
  expect(await screen.findByText("This exam is read-only.")).toBeVisible();
  expect(
    screen.getByRole("textbox", { name: "Answer to question 1" }),
  ).toHaveAttribute("readonly");
  expect(screen.getByRole("button", { name: "Save draft" })).toBeDisabled();
});

it("does not request private exam data offline", async () => {
  fake.online = false;
  openExam();
  expect(
    await screen.findByText("Text exams are available online."),
  ).toBeVisible();
  expect(fake.rpc).not.toHaveBeenCalled();
});

it("gives every answer a distinct name and associates the correct prompt", async () => {
  backend({
    ...beforeOpening,
    now: "2026-11-26T05:15:00+00:00",
    exam: {
      ...beforeOpening.exam!,
      questions: [
        { prompt: "Describe the default route.", max_points: 10 },
        { prompt: "Explain route priority.", max_points: 8 },
      ],
    },
  });
  openExam();
  const first = await screen.findByRole("textbox", {
    name: "Answer to question 1",
  });
  expect(first).toHaveAccessibleDescription("Describe the default route.");
  expect(
    screen.getByRole("textbox", { name: "Answer to question 2" }),
  ).toHaveAccessibleDescription("Explain route priority.");
  expect(screen.getByRole("status")).toHaveTextContent(
    "Saved drafts remain open until you submit them.",
  );
  expect(screen.getByRole("timer")).toHaveTextContent("45 minutes remaining");

  fireEvent.change(first, { target: { value: "My current answer" } });
  expect(screen.getByText(/You have unsaved answers/)).toBeVisible();
  const unsaved = new Event("beforeunload", { cancelable: true });
  expect(window.dispatchEvent(unsaved)).toBe(false);

  fireEvent.change(first, { target: { value: "" } });
  expect(
    screen.queryByText(/You have unsaved answers/),
  ).not.toBeInTheDocument();
  const reverted = new Event("beforeunload", { cancelable: true });
  expect(window.dispatchEvent(reverted)).toBe(true);
});

it("preserves unsaved answers and blocks writes after another browser updates a draft", async () => {
  const open: TextExamState = {
    ...beforeOpening,
    now: "2026-11-26T05:15:00+00:00",
    exam: {
      ...beforeOpening.exam!,
      questions: [{ prompt: "Describe the default route.", max_points: 10 }],
    },
    attempt: { revision: 2, answers: ["Previously saved"], submitted_at: null },
  };
  backend(open);
  const client = openExam();
  const answer = await screen.findByRole("textbox", {
    name: "Answer to question 1",
  });
  fireEvent.change(answer, { target: { value: "My current edit" } });

  backend({
    ...open,
    attempt: {
      revision: 3,
      answers: ["Other browser edit"],
      submitted_at: null,
    },
  });
  await act(async () =>
    client.invalidateQueries({
      queryKey: ["course-text-exam", "learner", run],
    }),
  );
  expect(answer).toHaveValue("My current edit");
  expect(
    await screen.findByText(/Saved answers changed in another session/),
  ).toBeVisible();
  expect(screen.getByRole("button", { name: "Save draft" })).toBeDisabled();
  expect(
    fake.rpc.mock.calls.every(([name]) => name === "course_text_exam"),
  ).toBe(true);

  fireEvent.click(screen.getByRole("button", { name: "Use saved answers" }));
  expect(answer).toHaveValue("Other browser edit");
  fireEvent.change(answer, {
    target: { value: "Reconciled at revision three" },
  });
  const revisionFour: TextExamState = {
    ...open,
    attempt: {
      revision: 4,
      answers: ["Reconciled at revision three"],
      submitted_at: null,
    },
  };
  fake.rpc.mockImplementation((name: string) =>
    name === "course_text_exam_action"
      ? Promise.resolve({ data: 4, error: null })
      : { abortSignal: async () => ({ data: revisionFour, error: null }) },
  );
  fireEvent.click(screen.getByRole("button", { name: "Save draft" }));
  await waitFor(() =>
    expect(fake.rpc).toHaveBeenCalledWith("course_text_exam_action", {
      p_run_id: run,
      p_action: "save_answers",
      p_revision: 1,
      p_expected: 3,
      p_payload: { answers: ["Reconciled at revision three"] },
    }),
  );
  await waitFor(() =>
    expect(
      screen.queryByText(/You have unsaved answers/),
    ).not.toBeInTheDocument(),
  );
  expect(answer).toHaveValue("Reconciled at revision three");
});

it.each([false, true])(
  "hides answers through read errors and recovers edits only after a transient failure (access denied: %s)",
  async (denied) => {
    const open: TextExamState = {
      ...beforeOpening,
      now: "2026-11-26T05:15:00+00:00",
      exam: {
        ...beforeOpening.exam!,
        questions: [{ prompt: "Describe the default route.", max_points: 10 }],
      },
    };
    backend(open);
    const client = openExam();
    const queryKey = ["course-text-exam", "learner", run];
    const answer = await screen.findByRole("textbox", {
      name: "Answer to question 1",
    });
    fireEvent.change(answer, {
      target: { value: "Unsaved fictional exam answer" },
    });
    fake.rpc.mockImplementation(() => ({
      abortSignal: async () => ({
        data: null,
        error: denied ? { code: "42501" } : new TypeError("Network error"),
      }),
    }));
    await act(async () => client.invalidateQueries({ queryKey }));
    await waitFor(() => expect(answer).not.toBeInTheDocument());
    backend(open);
    await act(async () => client.invalidateQueries({ queryKey }));
    expect(
      await screen.findByRole("textbox", { name: "Answer to question 1" }),
    ).toHaveValue(denied ? "" : "Unsaved fictional exam answer");
  },
);

it("keeps unsaved marks and feedback visible after another reviewer saves, then writes only against the reviewed revision", async () => {
  const { current, refresh } = markExam(
    reviewSnapshot(2, [6, 6], "Saved feedback"),
  );
  const points = await selectFirstReview();
  const feedback = screen.getByRole("textbox", { name: "Feedback" });
  fireEvent.change(points, { target: { value: "8" } });
  fireEvent.change(feedback, { target: { value: "My current feedback" } });
  expect(screen.getByText("14 out of 20 points · Passed")).toBeVisible();
  expect(screen.getByText("Your review has unsaved changes.")).toBeVisible();
  expect(
    window.dispatchEvent(new Event("beforeunload", { cancelable: true })),
  ).toBe(false);

  current.review = reviewSnapshot(3, [5, 6], "Their newer feedback");
  await act(refresh);
  expect(await screen.findByText(/^The saved review changed/)).toBeVisible();
  expect(points).toHaveValue(8);
  expect(feedback).toHaveValue("My current feedback");
  expect(points).toHaveAttribute("readonly");
  expect(
    screen.getByRole("button", { name: "Save review draft" }),
  ).toBeDisabled();
  fireEvent.submit(points.closest("form")!);
  expect(
    fake.rpc.mock.calls.some(([name]) => name === "course_text_exam_action"),
  ).toBe(false);

  fireEvent.click(screen.getByRole("button", { name: "Load saved review" }));
  expect(points).toHaveValue(5);
  expect(feedback).toHaveValue("Their newer feedback");
  fireEvent.change(points, { target: { value: "9" } });
  fireEvent.click(screen.getByRole("button", { name: "Save review draft" }));
  await waitFor(() =>
    expect(fake.rpc).toHaveBeenCalledWith("course_text_exam_action", {
      p_run_id: run,
      p_action: "save_review",
      p_revision: 1,
      p_expected: 3,
      p_payload: {
        learner_id: firstCandidate,
        points: [9, 6],
        feedback: "Their newer feedback",
      },
    }),
  );
  expect(await screen.findByText("Saved.")).toBeVisible();
  expect(
    screen.queryByText("Your review has unsaved changes."),
  ).not.toBeInTheDocument();
  expect(
    window.dispatchEvent(new Event("beforeunload", { cancelable: true })),
  ).toBe(true);
});

it("finds the next ungraded learner and keeps the current draft until a switch is confirmed", async () => {
  markExam(reviewSnapshot(2, [6, 6]));
  const points = await selectFirstReview();
  expect(
    screen.getByRole("option", { name: "Learner A · Review draft" }),
  ).toHaveProperty("selected", true);
  expect(
    screen.getByRole("option", { name: "Learner B · Ungraded" }),
  ).toBeInTheDocument();
  fireEvent.change(points, { target: { value: "8" } });
  const next = screen.getByRole("button", { name: "Next ungraded submission" });
  fireEvent.click(next);
  const dialog = within(
    screen.getByRole("dialog", { name: "Discard changes" }),
  );
  expect(
    fake.rpc.mock.calls.some(
      ([, args]) => args.p_learner_id === secondCandidate,
    ),
  ).toBe(false);
  fireEvent.click(dialog.getByRole("button", { name: "Keep editing" }));
  expect(points).toHaveValue(8);

  fireEvent.click(next);
  fireEvent.click(
    within(screen.getByRole("dialog", { name: "Discard changes" })).getByRole(
      "button",
      { name: "Discard changes" },
    ),
  );
  expect(await screen.findByText("Second response")).toBeVisible();
  expect(
    screen.getByRole("spinbutton", { name: "Points for question 1" }),
  ).toHaveValue(null);
  expect(fake.rpc).toHaveBeenCalledWith("course_text_exam", {
    p_run_id: run,
    p_revision: 1,
    p_learner_id: secondCandidate,
    p_offset: 0,
  });
});

it("keeps exam authoring reachable after opening a learner in the only published sitting", async () => {
  markExam(reviewSnapshot(2, [6, 6]), "full");
  await selectFirstReview();
  const sitting = screen.getByRole("combobox", { name: "Exam version" });
  expect(sitting).toHaveValue("1");
  fireEvent.change(sitting, { target: { value: "" } });
  expect(await screen.findByText("Edit exam draft")).toBeVisible();
});

it.each([false, true])(
  "holds a review in memory through retries only while access remains permitted (denied: %s)",
  async (denied) => {
    const { current, refresh } = markExam(reviewSnapshot(2, [6, 6]));
    const points = await selectFirstReview();
    fireEvent.change(points, { target: { value: "8" } });
    current.error = denied ? { code: "42501" } : new TypeError("Network error");
    await act(refresh);
    await waitFor(() =>
      expect(
        screen.queryByRole("spinbutton", { name: "Points for question 1" }),
      ).not.toBeInTheDocument(),
    );
    current.error = undefined;
    await act(refresh);
    expect(
      await screen.findByRole("spinbutton", { name: "Points for question 1" }),
    ).toHaveValue(denied ? 6 : 8);
  },
);

it("accepts only the action-specific schema and exact revision input", () => {
  const command = {
    p_run_id: run,
    p_action: "submit",
    p_expected: 3,
    p_revision: 1,
    p_payload: { answers: ["Use the configured next hop."] },
  };
  expect(textExamCommand.safeParse(command).success).toBe(true);
  expect(
    textExamCommand.safeParse({ ...command, p_revision: null }).success,
  ).toBe(false);
  expect(
    textExamCommand.safeParse({
      ...command,
      p_payload: { ...command.p_payload, learner_id: run },
    }).success,
  ).toBe(false);
});

it("saves the selected sitting and the selected allowance revision from the manager form", async () => {
  const learner = "633c3d79-6851-4638-b2e5-6a05cc9fd24a";
  backend({
    ...beforeOpening,
    staff: true,
    can_author: true,
    head_revision: 1,
    time_allowances: {
      rows: [
        {
          learner_id: learner,
          name: "Fictional learner",
          revision: 3,
          extra_minutes: 15,
        },
      ],
      has_more: false,
    },
  });
  openExam();
  const disclosure = await screen.findByText("Manage extra time");
  disclosure.closest("details")!.open = true;
  fireEvent.change(
    screen.getByRole("combobox", { name: "Learner receiving extra time" }),
    {
      target: { value: learner },
    },
  );
  const minutes = screen.getByRole("spinbutton", {
    name: "Extra time in minutes",
  });
  expect(minutes).toHaveValue(15);
  fireEvent.change(minutes, { target: { value: "481" } });
  expect(
    screen.getByRole("button", { name: "Save extra time" }),
  ).toBeDisabled();
  fireEvent.change(minutes, { target: { value: "0" } });
  fake.rpc.mockResolvedValueOnce({ data: 4, error: null });
  fireEvent.click(screen.getByRole("button", { name: "Save extra time" }));
  await waitFor(() =>
    expect(fake.rpc).toHaveBeenCalledWith("course_text_exam_action", {
      p_run_id: run,
      p_action: "set_extra_time",
      p_revision: 1,
      p_expected: 3,
      p_payload: { learner_id: learner, extra_minutes: 0 },
    }),
  );
});
