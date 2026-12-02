/** Verify grade release, conflict handling and the learner and grace projections. */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import { CourseGradebook } from "./course-gradebook";
import {
  courseGradePolicySchema,
  type CourseGradebook as Projection,
} from "./course-gradebook-schema";
import "./i18n";

const { rpc, useOnline } = vi.hoisted(() => ({
  rpc: vi.fn(),
  useOnline: vi.fn(),
}));
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc }) }));
vi.mock("../../lib/online", () => ({
  requireOnline: vi.fn(),
  useOnline,
}));

const time = "2026-11-26T07:00:00Z";
const attempt = {
  id: "fictional-attempt",
  quiz_version: 2,
  passed: true,
  score: 82,
  created_at: time,
};
const preview = { grade_percent: 82, grade_label: null };
const grade = {
  ...preview,
  attempt_id: attempt.id,
  quiz_version: 2,
  revision: 1,
  score: 82,
  passed: true,
  corrected: false,
  policy_version: 1,
  published_at: time,
};
let data: Projection;

function mount(staff: boolean, academy = false, readOnly = false) {
  const client = new QueryClient();
  const content = () => (
    <QueryClientProvider client={client}>
      <CourseGradebook
        actor="fictional-actor"
        courseId="fictional-course"
        active
        academy={academy}
        staff={staff}
        readOnly={readOnly}
      />
    </QueryClientProvider>
  );
  const view = render(content());
  return () => view.rerender(content());
}

beforeEach(async () => {
  await i18n.changeLanguage("en");
  useOnline.mockReturnValue(true);
  data = {
    can_manage: true,
    policy: { version: 1, scheme: "percentage", bands: [], created_at: time },
    learners: [
      {
        user_id: "fictional-learner",
        name: "Fictional Learner",
        status: "enrolled",
        best_attempt: attempt,
        preview,
        grade: null,
      },
    ],
    own_grade: null,
    total: 1,
    offset: 0,
    limit: 20,
  };
  rpc.mockImplementation((name) => {
    if (name === "course_gradebook")
      return { abortSignal: async () => ({ data, error: null }) };
    data = { ...data, learners: [{ ...data.learners[0], grade }] };
    return Promise.resolve({ data: { revision: 1 }, error: null });
  });
});
afterEach(() => {
  cleanup();
  rpc.mockReset();
});

it("hides an already loaded grade while offline and restores it online", async () => {
  data.own_grade = grade;
  const rerender = mount(false);
  expect(await screen.findByText(/Published grade: 82%/)).toBeVisible();

  useOnline.mockReturnValue(false);
  rerender();
  expect(screen.queryByText(/Published grade: 82%/)).not.toBeInTheDocument();
  expect(screen.getByRole("status")).toHaveTextContent(/online/i);

  useOnline.mockReturnValue(true);
  rerender();
  expect(await screen.findByText(/Published grade: 82%/)).toBeVisible();
});

it("requests only the learner's own history and loads older revisions with the returned cursor", async () => {
  data.own_grade = { ...grade, revision: 2 };
  rpc.mockImplementation((name, parameters) => ({
    abortSignal: async () => ({
      error: null,
      data:
        name === "course_gradebook"
          ? data
          : parameters.p_before_revision === null
            ? { revisions: [data.own_grade], next_before: 2 }
            : { revisions: [grade], next_before: null },
    }),
  }));
  mount(false);
  const open = await screen.findByText("Grade history");
  const details = open.closest("details")!;
  expect(rpc).not.toHaveBeenCalledWith(
    "course_gradebook_history",
    expect.anything(),
  );
  details.open = true;
  fireEvent(details, new Event("toggle"));
  fireEvent.click(
    await screen.findByRole("button", { name: "Load older revisions" }),
  );
  expect(
    await screen.findByText("Published grade: 82% (revision 1)"),
  ).toBeVisible();
  expect(rpc).toHaveBeenCalledWith("course_gradebook_history", {
    p_run_id: "fictional-course",
    p_user_id: null,
    p_before_revision: 2,
    p_limit: 20,
  });
  expect(
    screen.queryByRole("button", { name: "Export published grades as CSV" }),
  ).not.toBeInTheDocument();
});

it.each([
  { status: 503, code: "service_unavailable", retain: true },
  { status: 403, code: "42501", retain: false },
])(
  "handles grade history pagination errors with status $status",
  async ({ status, code, retain }) => {
    data.own_grade = { ...grade, revision: 3 };
    let rejectOlder = true;
    rpc.mockImplementation((name, parameters) => ({
      abortSignal: async () => {
        if (name === "course_gradebook") return { data, error: null };
        if (parameters.p_before_revision === null)
          return {
            data: { revisions: [{ ...grade, revision: 2 }], next_before: 2 },
            error: null,
          };
        if (rejectOlder) return { data: null, error: { code }, status };
        return { data: { revisions: [grade], next_before: null }, error: null };
      },
    }));
    mount(false);
    const details = (await screen.findByText("Grade history")).closest(
      "details",
    )!;
    details.open = true;
    fireEvent(details, new Event("toggle"));
    const latestHistory = "Published grade: 82% (revision 2)";
    expect(await screen.findByText(latestHistory)).toBeVisible();
    fireEvent.click(
      screen.getByRole("button", { name: "Load older revisions" }),
    );
    await screen.findByRole("alert");

    if (retain) {
      expect(screen.getByText(latestHistory)).toBeVisible();
      rejectOlder = false;
      fireEvent.click(screen.getByRole("button", { name: "Try again" }));
      expect(
        await screen.findByText("Published grade: 82% (revision 1)"),
      ).toBeVisible();
    } else {
      expect(screen.queryByText(latestHistory)).toBeNull();
      expect(
        screen.queryByRole("button", { name: "Load older revisions" }),
      ).toBeNull();
    }
  },
);

it("recalculates from the reviewed replacement attempt and requires an internal reason", async () => {
  data.learners[0].grade = grade;
  data.learners[0].best_attempt = { ...attempt, id: "replacement-attempt" };
  mount(true);
  fireEvent.click(
    await screen.findByRole("button", {
      name: "Recalculate using current preview",
    }),
  );
  const release = screen.getByRole("button", {
    name: "Publish recalculated grade",
  });
  expect(release).toBeDisabled();
  fireEvent.change(screen.getByLabelText("Internal reason"), {
    target: { value: "Reviewed new quiz" },
  });
  fireEvent.click(release);
  await waitFor(() =>
    expect(rpc).toHaveBeenCalledWith("course_workspace_action", {
      p_run_id: "fictional-course",
      p_action: "gradebook_publish",
      p_expected_version: 1,
      p_payload: {
        user_id: "fictional-learner",
        attempt_id: "replacement-attempt",
        expected_revision: 1,
        reason: "Reviewed new quiz",
      },
    }),
  );
});

it("requires distinct bands and a zero threshold", () => {
  const parse = (bands: { minimum: number; label: string }[]) =>
    courseGradePolicySchema.safeParse({ scheme: "bands", bands }).success;
  expect(
    parse([
      { minimum: 0, label: "Not yet" },
      { minimum: 70, label: "Competent" },
    ]),
  ).toBe(true);
  expect(
    parse([
      { minimum: 1, label: "Not yet" },
      { minimum: 70, label: "Competent" },
    ]),
  ).toBe(false);
  expect(
    parse([
      { minimum: 0, label: "Not yet" },
      { minimum: 0, label: "Competent" },
    ]),
  ).toBe(false);
  expect(
    parse([
      { minimum: 0, label: " Competent " },
      { minimum: 70, label: "competent" },
    ]),
  ).toBe(false);
});

it("publishes the reviewed attempt and policy version without supplying a score", async () => {
  mount(true);
  expect(await screen.findByText("Preview: 82%")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Publish grade" }));
  expect(
    await screen.findByText("Published grade: 82% (revision 1)"),
  ).toBeTruthy();
  expect(rpc).toHaveBeenCalledWith("course_workspace_action", {
    p_run_id: "fictional-course",
    p_action: "gradebook_publish",
    p_expected_version: 1,
    p_payload: {
      user_id: "fictional-learner",
      attempt_id: attempt.id,
      expected_revision: 0,
      reason: "",
    },
  });
});

it("keeps a rejected correction visible and requires refresh on a version conflict", async () => {
  data.learners[0].grade = grade;
  rpc.mockImplementation((name) =>
    name === "course_gradebook"
      ? { abortSignal: async () => ({ data, error: null }) }
      : Promise.resolve({ data: null, error: { code: "PT409" } }),
  );
  mount(true, true);
  fireEvent.click(await screen.findByRole("button", { name: "Correct grade" }));
  fireEvent.change(screen.getByLabelText("New grade"), {
    target: { value: "90" },
  });
  fireEvent.change(screen.getByLabelText("Internal reason"), {
    target: { value: "Fictional review" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Publish correction" }));
  expect((await screen.findByRole("alert")).textContent).toContain(
    "The preview has changed",
  );
  expect(
    (screen.getByLabelText("Internal reason") as HTMLTextAreaElement).value,
  ).toBe("Fictional review");
  expect(rpc).toHaveBeenCalledWith(
    "academy_learning_action",
    expect.objectContaining({
      p_action: "gradebook_correct",
      p_expected_version: 1,
      p_payload: {
        user_id: "fictional-learner",
        grade_value: "90",
        expected_revision: 1,
        reason: "Fictional review",
      },
    }),
  );
});

it("renders only the published personal mark for a participant in German", async () => {
  await i18n.changeLanguage("de");
  data = {
    ...data,
    can_manage: false,
    policy: null,
    learners: [],
    own_grade: grade,
    total: 0,
  };
  mount(false);
  await waitFor(() =>
    expect(screen.getByRole("status").textContent).toContain(
      "Freigegebene Note: 82%",
    ),
  );
  expect(screen.queryByText("Fictional Learner")).toBeNull();
  expect(
    screen.queryByRole("button", { name: "Notenskala speichern" }),
  ).toBeNull();
});

it("turns off all grading controls in Academy grace", async () => {
  mount(true, true, true);
  expect(await screen.findByText("Preview: 82%")).toBeTruthy();
  expect(
    screen.queryByRole("button", { name: /save grading scale|publish grade/i }),
  ).toBeNull();
});
