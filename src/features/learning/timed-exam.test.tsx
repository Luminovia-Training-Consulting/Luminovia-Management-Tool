import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import {
  ExamGrades,
  ExamTimeAllowance,
  LearnerExam,
  PublishedExamResults,
} from "./timed-exam";
import type { TimedExam } from "./timed-exam-schema";

const { rpc, upload } = vi.hoisted(() => ({ rpc: vi.fn(), upload: vi.fn() }));
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc }) }));
vi.mock("../files/api", () => ({
  acceptedFiles: ".pdf",
  uploadCourseSubmission: upload,
}));

const run = "19bcd476-8f8b-4cc8-9e5d-19dea2550be2";
const version = "ef67dd2e-eb97-40f1-81f4-dcb6ef7ef28a";
const actor = "fictional-learner";
const client = new QueryClient();

afterEach(() => {
  cleanup();
  client.clear();
  vi.resetAllMocks();
});

/** One result already stored as a draft for the current grading window. */
function gradeFixture() {
  const stamp = "2026-11-23T10:00:00+10:00";
  const exam: TimedExam = {
    title: "Fictional exam grade import",
    required: true,
    published: false,
    visible_from: stamp,
    starts_at: stamp,
    ends_at: stamp,
    pass_percent: 60,
    version: 2,
    grading_open: true,
    open: false,
    can_submit: false,
    can_grade: true,
    submitted_at: null,
    draft: null,
    rows: [
      {
        participant_id: version,
        name: "Fictional participant",
        score: 65,
        submitted_at: null,
        version_id: null,
        file_name: null,
        grade_import_eligible: true,
      },
    ],
  };
  const view = (snapshot: TimedExam) => (
    <QueryClientProvider client={client}>
      <ExamGrades actor={actor} run={run} exam={snapshot} />
    </QueryClientProvider>
  );
  return { exam, view };
}

it("reviews a spreadsheet replacement against its captured examination version", async () => {
  await i18n.changeLanguage("en");
  const { exam, view } = gradeFixture();
  const rendered = render(view(exam));
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole(
      "button",
      { name: "Import exam grades" },
      { timeout: 5000 },
    ),
  );
  const dialog = within(screen.getByRole("dialog"));
  const spreadsheet = (examVersion: number) =>
    Object.assign(new File([], "scores.csv"), {
      arrayBuffer: async () =>
        new TextEncoder().encode(
          `course_id,exam_version,participant_id,name,score\n${run},${examVersion},${version},Alternate name,81`,
        ).buffer,
    });
  await user.upload(
    dialog.getByLabelText("Choose grade spreadsheet"),
    spreadsheet(2),
  );
  expect(await dialog.findByText("65% → 81%")).toBeVisible();
  const apply = dialog.getByRole("button", { name: "Save 1 grade as draft" });
  expect(apply).toBeDisabled();
  await user.click(
    dialog.getByRole("checkbox", { name: "Replace 1 saved draft" }),
  );
  expect(apply).toBeEnabled();
  expect(rpc).not.toHaveBeenCalled();
  rendered.rerender(view({ ...exam, version: 3 }));
  expect(apply).toBeDisabled();
  expect(
    dialog.getByText(/^The exam, grades or learners changed/),
  ).toBeVisible();
  await user.upload(
    dialog.getByLabelText("Choose grade spreadsheet"),
    spreadsheet(3),
  );
  await user.click(
    await dialog.findByRole("checkbox", { name: "Replace 1 saved draft" }),
  );
  rpc.mockResolvedValue({ data: 1, error: null });
  const applyCurrent = dialog.getByRole("button", {
    name: "Save 1 grade as draft",
  });
  expect(applyCurrent).toBeEnabled();
  await user.click(applyCurrent);
  expect(await dialog.findByText("1 grade was saved as draft.")).toBeVisible();
  expect(rpc).toHaveBeenCalledExactlyOnceWith("import_course_exam_grades", {
    p_run_id: run,
    p_version: 3,
    p_rows: [{ participant_id: version, expected_score: 65, score: 81 }],
  });
});

function seedGradeViews() {
  const affected = [
    ["published-exam-results", actor, version, undefined, run],
    ["published-exam-results", actor, version, undefined, undefined],
    ["weighted-course-gradebook", actor, run, version, null],
  ];
  const other = [
    ["published-exam-results", actor, version, undefined, "other"],
    ["weighted-course-gradebook", actor, "other", version, null],
  ];
  for (const key of [...affected, ...other]) client.setQueryData(key, {});
  return (published: boolean) => {
    for (const key of affected)
      expect(client.getQueryState(key)?.isInvalidated).toBe(published);
    for (const key of other)
      expect(client.getQueryState(key)?.isInvalidated).toBe(false);
  };
}

it("keeps a manual draft on refresh and requires review before saving against a new exam version", async () => {
  const checkGradeViews = seedGradeViews();
  await i18n.changeLanguage("en");
  const { exam, view } = gradeFixture();
  const rendered = render(view(exam));
  const user = userEvent.setup();
  const score = screen.getByRole("spinbutton", {
    name: /Score.*Fictional participant/,
  });
  await user.clear(score);
  await user.type(score, "81");
  const save = screen.getByRole("button", { name: "Save grades" });
  expect(save).toBeEnabled();

  rendered.rerender(
    view({ ...exam, version: 3, rows: [{ ...exam.rows[0], score: 77 }] }),
  );
  expect(score).toHaveValue(81);
  expect(save).toBeDisabled();
  expect(screen.getByText(/^The exam or its grades changed/)).toBeVisible();
  expect(rpc).not.toHaveBeenCalled();

  await user.click(screen.getByRole("button", { name: "Load current grades" }));
  expect(score).toHaveValue(77);
  await user.clear(score);
  await user.type(score, "88");
  rpc.mockResolvedValue({ data: true, error: null });
  await user.click(save);
  expect(await screen.findByText("Saved.")).toBeVisible();
  expect(rpc).toHaveBeenCalledExactlyOnceWith("save_course_exam_grades", {
    p_run_id: run,
    p_scores: { [version]: 88 },
    p_version: 3,
    p_publish: false,
  });
  checkGradeViews(false);
});

it("keeps a grade release confirmation tied to its reviewed snapshot", async () => {
  const checkGradeViews = seedGradeViews();
  await i18n.changeLanguage("en");
  const { exam, view } = gradeFixture();
  const rendered = render(view(exam));
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "Publish grades" }));
  const dialog = within(screen.getByRole("dialog"));
  const release = dialog.getByRole("button", { name: "Publish grades" });
  expect(release).toBeEnabled();
  rendered.rerender(view({ ...exam, version: 3 }));
  expect(release).toBeDisabled();
  expect(dialog.getByText(/^The exam or its grades changed/)).toBeVisible();
  expect(rpc).not.toHaveBeenCalled();
  await user.click(dialog.getByRole("button", { name: "Load current grades" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  rpc.mockResolvedValue({ data: true, error: null });
  await user.click(screen.getByRole("button", { name: "Publish grades" }));
  await user.click(
    within(screen.getByRole("dialog")).getByRole("button", {
      name: "Publish grades",
    }),
  );
  expect(rpc).toHaveBeenCalledExactlyOnceWith("save_course_exam_grades", {
    p_run_id: run,
    p_scores: {},
    p_version: 3,
    p_publish: true,
  });
  checkGradeViews(true);
});

it("explains incomplete PDF exam grades and shows published results as read-only for a company", async () => {
  await i18n.changeLanguage("en");
  const { exam, view } = gradeFixture();
  const row = { ...exam.rows[0], submitted_at: exam.ends_at };
  const rendered = render(view({ ...exam, rows: [{ ...row, score: null }] }));
  expect(screen.getByRole("button", { name: "Publish grades" })).toBeDisabled();
  expect(screen.getByText(/^Enter at least one grade/)).toBeVisible();
  rendered.rerender(
    view({ ...exam, can_grade: false, published: true, rows: [row] }),
  );
  expect(
    screen.getByRole("heading", { name: "PDF exam results" }),
  ).toBeVisible();
  expect(screen.getByText("65%")).toBeVisible();
  expect(screen.queryByRole("spinbutton")).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "Publish grades" }),
  ).not.toBeInTheDocument();
  expect(rpc).not.toHaveBeenCalled();
});

it("keeps a scanned upload as a draft until the learner confirms within the individual window", async () => {
  await i18n.changeLanguage("en");
  const now = Date.now();
  const receipt = new Date(now).toISOString();
  const exam: TimedExam = {
    title: "Fictional exam",
    visible_from: new Date(now - 60_000).toISOString(),
    starts_at: new Date(now - 30_000).toISOString(),
    ends_at: new Date(now - 1_000).toISOString(),
    learner_ends_at: new Date(now + 60_000).toISOString(),
    pass_percent: 60,
    version: 1,
    required: true,
    published: false,
    open: true,
    grading_open: false,
    can_submit: true,
    can_grade: false,
    submitted_at: null,
    draft: null,
    rows: [],
  };
  upload.mockResolvedValue({ status: "clean", current_version_id: version });
  rpc.mockResolvedValue({ data: receipt, error: null });
  const user = userEvent.setup();
  const view = (snapshot: TimedExam) => (
    <QueryClientProvider client={client}>
      <LearnerExam
        actor={actor}
        run={run}
        zone="Australia/Brisbane"
        exam={snapshot}
        now={now}
      />
    </QueryClientProvider>
  );
  const rendered = render(
    view({
      ...exam,
      student_paper_available: false,
      can_submit: false,
    }),
  );
  expect(screen.getByText(/^The exam window is open/)).toBeVisible();
  expect(screen.queryByLabelText("Completed exam")).not.toBeInTheDocument();
  expect(rpc).not.toHaveBeenCalled();
  rendered.rerender(view({ ...exam, student_paper_available: true }));
  expect(screen.getByRole("timer")).toHaveTextContent("1 minute remaining");
  const file = new File(["fictional"], "filled.pdf", {
    type: "application/pdf",
  });
  await user.upload(screen.getByLabelText("Completed exam"), file);
  await user.click(screen.getByRole("button", { name: "Upload file" }));
  await user.click(await screen.findByRole("button", { name: "Submit exam" }));
  expect(upload).toHaveBeenCalledWith(file, run, expect.any(String), true);
  expect(rpc).not.toHaveBeenCalled();
  await user.click(
    within(screen.getByRole("dialog")).getByRole("button", {
      name: "Submit exam",
    }),
  );
  expect(rpc).toHaveBeenCalledExactlyOnceWith("submit_course_exam", {
    p_run_id: run,
    p_version_id: version,
  });
  expect(await screen.findByText(/^Submitted on /)).toBeVisible();
  expect(screen.queryByRole("timer")).not.toBeInTheDocument();
  expect(screen.queryByLabelText("Completed exam")).not.toBeInTheDocument();
});

it("saves the selected participant’s time allowance from its reviewed revision", async () => {
  await i18n.changeLanguage("en");
  const stamp = "2026-11-23T10:00:00+10:00";
  const exam: TimedExam = {
    title: "Fictional written examination",
    visible_from: stamp,
    starts_at: stamp,
    ends_at: stamp,
    pass_percent: 60,
    version: 1,
    required: true,
    published: false,
    open: false,
    grading_open: false,
    can_grade: true,
    can_submit: false,
    can_set_extra_time: true,
    submitted_at: null,
    draft: null,
    rows: [
      {
        participant_id: version,
        name: "Fictional participant",
        submitted_at: null,
        version_id: null,
        file_name: null,
        score: null,
        time_allowance: { extra_minutes: 15, revision: 2 },
      },
    ],
  };
  rpc.mockResolvedValue({ data: 3, error: null });
  const user = userEvent.setup();
  render(
    <QueryClientProvider client={client}>
      <ExamTimeAllowance actor="manager" run={run} exam={exam} />
    </QueryClientProvider>,
  );
  await user.selectOptions(screen.getByLabelText("Participant"), version);
  const minutes = screen.getByLabelText("Additional minutes");
  expect(minutes).toHaveValue(15);
  await user.clear(minutes);
  await user.type(minutes, "30");
  await user.click(screen.getByRole("button", { name: "Save exam time" }));
  expect(await screen.findByText("Saved.")).toBeVisible();
  expect(rpc).toHaveBeenCalledExactlyOnceWith("set_course_exam_extra_time", {
    p_run_id: run,
    p_participant_id: version,
    p_extra_minutes: 30,
    p_expected_revision: 2,
  });
});

it("shows the published percentage, pass status and cross-course average", async () => {
  await i18n.changeLanguage("en");
  rpc.mockResolvedValue({
    data: {
      average: 75.5,
      results: [
        {
          run_id: run,
          course: "Fictional course",
          title: "Practical exam",
          score: 82,
          passed: true,
          published_at: "2026-11-23T10:00:00+10:00",
        },
        {
          run_id: version,
          course: "Fictional second course",
          title: "Written exam",
          score: 69,
          passed: false,
          published_at: "2026-11-20T10:00:00+10:00",
        },
      ],
    },
    error: null,
  });
  render(
    <QueryClientProvider client={client}>
      <PublishedExamResults actor={actor} />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Average 75.5%")).toBeVisible();
  expect(screen.getByText(/82%.*Passed/)).toBeVisible();
  expect(screen.getByText(/69%.*Did not pass/)).toBeVisible();
  expect(rpc).toHaveBeenCalledExactlyOnceWith("published_course_exam_results", {
    p_user_id: null,
    p_organisation_id: null,
  });
});

it("requests the exact course and refreshes the result when changing courses", async () => {
  await i18n.changeLanguage("en");
  const published_at = "2026-11-23T10:00:00+10:00";
  rpc
    .mockResolvedValueOnce({
      data: {
        average: 82,
        results: [
          {
            run_id: run,
            course: "First course",
            title: "Practical exam",
            score: 82,
            passed: true,
            published_at,
          },
        ],
      },
      error: null,
    })
    .mockResolvedValueOnce({
      data: {
        average: 48,
        results: [
          {
            run_id: version,
            course: "Second course",
            title: "Written exam",
            score: 48,
            passed: false,
            published_at,
          },
        ],
      },
      error: null,
    });
  const view = (course: string) => (
    <QueryClientProvider client={client}>
      <PublishedExamResults actor={actor} run={course} />
    </QueryClientProvider>
  );
  const rendered = render(view(run));
  expect(
    await screen.findByText("First course · Practical exam"),
  ).toBeVisible();
  expect(rpc).toHaveBeenNthCalledWith(1, "published_course_exam_results", {
    p_user_id: null,
    p_organisation_id: null,
    p_run_id: run,
  });
  rendered.rerender(view(version));
  expect(await screen.findByText("Second course · Written exam")).toBeVisible();
  expect(rpc).toHaveBeenNthCalledWith(2, "published_course_exam_results", {
    p_user_id: null,
    p_organisation_id: null,
    p_run_id: version,
  });
  expect(rpc).toHaveBeenCalledTimes(2);
  expect(
    screen.queryByText("First course · Practical exam"),
  ).not.toBeInTheDocument();
  expect(screen.queryByText(/Average/)).not.toBeInTheDocument();
});

it.each(["deadline", "replacement"] as const)(
  "invalidates an open exam confirmation after %s",
  async (reason) => {
    await i18n.changeLanguage("en");
    const now = Date.now();
    const ends = now + 60_000;
    const replacement = "d3d92cee-8d9e-4345-bcb5-95bcd72a9ea1";
    const exam: TimedExam = {
      title: "Fictional exam",
      visible_from: new Date(now - 60_000).toISOString(),
      starts_at: new Date(now - 30_000).toISOString(),
      ends_at: new Date(ends).toISOString(),
      pass_percent: 60,
      version: 1,
      required: true,
      published: false,
      open: true,
      grading_open: false,
      can_submit: true,
      can_grade: false,
      submitted_at: null,
      draft: { version_id: version, name: "reviewed.pdf" },
      rows: [],
    };
    const view = (snapshot: TimedExam, currentTime: number) => (
      <QueryClientProvider client={client}>
        <LearnerExam
          actor={actor}
          run={run}
          zone="UTC"
          exam={snapshot}
          now={currentTime}
        />
      </QueryClientProvider>
    );
    const rendered = render(view(exam, now));
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: "Submit exam" }));
    expect(screen.getByRole("dialog")).toBeVisible();

    if (reason === "deadline") {
      rendered.rerender(view(exam, ends));
      expect(
        screen.queryByRole("button", { name: "Submit exam" }),
      ).not.toBeInTheDocument();
    } else {
      rendered.rerender(
        view(
          { ...exam, draft: { version_id: replacement, name: "new.pdf" } },
          now,
        ),
      );
    }
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(rpc).not.toHaveBeenCalled();

    if (reason === "replacement") {
      rpc.mockResolvedValue({ data: new Date(now).toISOString(), error: null });
      await user.click(screen.getByRole("button", { name: "Submit exam" }));
      await user.click(
        within(screen.getByRole("dialog")).getByRole("button", {
          name: "Submit exam",
        }),
      );
      expect(rpc).toHaveBeenCalledExactlyOnceWith("submit_course_exam", {
        p_run_id: run,
        p_version_id: replacement,
      });
      expect(await screen.findByText(/^Submitted on /)).toBeVisible();
    }
  },
);

it("shows a published exam as closed before the individual deadline", async () => {
  await i18n.changeLanguage("en");
  const now = Date.now();
  const { exam } = gradeFixture();
  render(
    <QueryClientProvider client={client}>
      <LearnerExam
        actor={actor}
        run={run}
        zone="Australia/Brisbane"
        now={now}
        exam={{
          ...exam,
          rows: [],
          visible_from: new Date(now - 300000).toISOString(),
          starts_at: new Date(now - 240000).toISOString(),
          ends_at: new Date(now - 120000).toISOString(),
          learner_ends_at: new Date(now + 60000).toISOString(),
          published: true,
        }}
      />
    </QueryClientProvider>,
  );
  expect(screen.getByRole("status")).toHaveTextContent(
    "The exam window has closed.",
  );
  expect(screen.queryByLabelText("Completed exam")).toBeNull();
});

it("closes the submit control at the effective deadline without waiting for the next poll", async () => {
  await i18n.changeLanguage("en");
  vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
  try {
    const now = Date.now();
    const { exam } = gradeFixture();
    render(
      <QueryClientProvider client={client}>
        <LearnerExam
          actor={actor}
          run={run}
          zone="Australia/Brisbane"
          now={now}
          exam={{
            ...exam,
            rows: [],
            visible_from: new Date(now - 300000).toISOString(),
            starts_at: new Date(now - 240000).toISOString(),
            ends_at: new Date(now - 120000).toISOString(),
            learner_ends_at: new Date(now + 1000).toISOString(),
            open: true,
            can_submit: true,
          }}
        />
      </QueryClientProvider>,
    );
    expect(screen.getByLabelText("Completed exam")).toBeVisible();
    await act(() => vi.advanceTimersByTimeAsync(1100));
    expect(screen.getByText("The exam window has closed.")).toBeVisible();
    expect(screen.queryByLabelText("Completed exam")).toBeNull();
  } finally {
    cleanup();
    vi.useRealTimers();
  }
});
