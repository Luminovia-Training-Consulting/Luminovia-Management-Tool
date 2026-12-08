/** Exercise the learner/staff workspace controls without replacing server integration tests. */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { MemoryRouter } from "react-router-dom";
import i18n from "../../lib/i18n";
import {
  rubricIsOrdered,
  type CourseAssignment,
} from "./course-assignment-schema";
import { CourseAssignments } from "./course-assignments";
import "./i18n";

const { rpc, upload, online } = vi.hoisted(() => ({
  rpc: vi.fn(),
  upload: vi.fn(),
  online: vi.fn(),
}));
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc }) }));
vi.mock("../../lib/online", () => ({
  requireOnline: vi.fn(),
  useOnline: online,
}));
vi.mock("../files/api", () => ({
  acceptedFiles: ".pdf",
  uploadCourseAssignmentSubmission: upload,
}));

const course = "11111111-1111-4111-8111-111111111111";
const actor = "22222222-2222-4222-8222-222222222222";
const student = "33333333-3333-4333-8333-333333333333";
const assignment = "44444444-4444-4444-8444-444444444444";
const fileVersion = "55555555-5555-4555-8555-555555555555";
const attempt = "66666666-6666-4666-8666-666666666666";
const dueAt = "2026-11-27T04:00:00+00:00";
let data: CourseAssignment;
let canManage: boolean;

function mount(
  staff = false,
  readOnly = false,
  zone = "Australia/Brisbane",
  client = false,
  path = "/",
) {
  const cache = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={cache}>
      <MemoryRouter initialEntries={[path]}>
        <CourseAssignments
          actor={staff || client ? actor : student}
          course={course}
          zone={zone}
          participants={[
            { user_id: student, name: "Fictional learner", status: "enrolled" },
          ]}
          staff={staff}
          client={client}
          readOnly={readOnly}
        />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return cache;
}

beforeEach(async () => {
  await i18n.changeLanguage("en");
  online.mockReturnValue(true);
  canManage = false;
  data = {
    assignment_id: assignment,
    title: "Fictional practical assignment",
    instructions: "Attach your course exercise.",
    due_at: dueAt,
    effective_due_at: dueAt,
    max_attempts: 2,
    rubric: [
      {
        label: "Evidence",
        levels: [
          { label: "Missing", points: 0 },
          { label: "Complete", points: 8 },
        ],
      },
    ],
    version: 1,
    published_version: 1,
    can_submit: true,
    extensions: [],
    teams: [],
    attempts: [],
  };
  rpc.mockImplementation(async (name, args) =>
    name === "course_assignments"
      ? {
          data: {
            can_manage: canManage,
            assignments: [
              {
                id: assignment,
                title: data.title,
                due_at: dueAt,
                published_version: 1,
              },
            ],
            detail: args.p_assignment_id ? data : null,
          },
          error: null,
        }
      : { error: null },
  );
  upload.mockResolvedValue({ current_version_id: fileVersion });
});
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

async function selectAssignment() {
  fireEvent.change(
    await screen.findByRole("combobox", { name: "Choose assignment" }),
    { target: { value: assignment } },
  );
  await screen.findByRole("heading", {
    name: "Fictional practical assignment",
  });
}

it("lets an authorised company plan work and extend a deadline without learner or review controls", async () => {
  canManage = true;
  data.can_submit = false;
  const reads = rpc.getMockImplementation()!;
  rpc.mockImplementation(async (name, args) =>
    name === "course_assignments"
      ? reads(name, args)
      : { data: { id: assignment }, error: null },
  );
  mount(false, false, "Europe/Berlin", true);
  await selectAssignment();
  expect(
    screen.getByText(/^Plan course assignments and deadlines/),
  ).toBeVisible();
  expect(
    screen.getByRole("button", { name: "Create assignment" }),
  ).toBeVisible();
  expect(screen.getByRole("button", { name: "Save draft" })).toBeVisible();
  expect(screen.queryByText("Assignment teams")).not.toBeInTheDocument();
  expect(
    screen.queryByText("No attempts have been submitted for this assignment."),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "Submit file" }),
  ).not.toBeInTheDocument();
  const deadline = within(
    screen.getByRole("group", { name: "Deadline extension" }),
  );
  fireEvent.change(deadline.getByLabelText("Participant"), {
    target: { value: student },
  });
  fireEvent.change(deadline.getByLabelText("Deadline (Europe/Berlin)"), {
    target: { value: "2030-10-27T04:30" },
  });
  fireEvent.click(deadline.getByRole("button", { name: "Save extension" }));
  await waitFor(() =>
    expect(rpc).toHaveBeenCalledWith("course_assignment_action", {
      p_run_id: course,
      p_assignment_id: assignment,
      p_action: "extend",
      p_payload: { user_id: student, due_at: "2030-10-27T03:30:00.000Z" },
      p_expected_version: 0,
    }),
  );
});

it("keeps the submitted exact scanned version on retry after a failed acknowledgement", async () => {
  mount();
  await selectAssignment();
  const pdf = new File(["synthetic PDF"], "fixture.pdf", {
    type: "application/pdf",
  });
  fireEvent.change(screen.getByLabelText("Choose file"), {
    target: { files: [pdf] },
  });
  const reads = rpc.getMockImplementation()!;
  let first = true;
  rpc.mockImplementation(async (name, args) => {
    if (name === "course_assignment_action" && first) {
      first = false;
      return { error: new Error("Response lost") };
    }
    return reads(name, args);
  });
  fireEvent.click(screen.getByRole("button", { name: "Submit file" }));
  await screen.findByText("Could not submit the file.");
  fireEvent.click(screen.getByRole("button", { name: "Submit file" }));
  const command = [
    "course_assignment_action",
    {
      p_run_id: course,
      p_assignment_id: assignment,
      p_action: "submit",
      p_payload: { file_version_id: fileVersion },
      p_expected_version: 1,
    },
  ];
  await waitFor(() =>
    expect(
      rpc.mock.calls.filter(([name]) => name === "course_assignment_action"),
    ).toEqual([command, command]),
  );
  expect(upload).toHaveBeenCalledTimes(1);
  expect(upload).toHaveBeenCalledWith(
    pdf,
    course,
    assignment,
    expect.any(String),
  );
});

it("lets a learner select the same local file for a new attempt after submitting", async () => {
  const user = userEvent.setup();
  mount();
  await selectAssignment();
  const pdf = new File(["synthetic PDF"], "fixture.pdf", {
    type: "application/pdf",
  });
  const input = screen.getByLabelText("Choose file");
  const submit = screen.getByRole("button", { name: "Submit file" });

  await user.upload(input, pdf);
  await user.click(submit);
  await waitFor(() => expect(submit).toBeDisabled());
  await waitFor(() => expect(input).toBeEnabled());
  await user.upload(input, pdf);
  expect(submit).toBeEnabled();
  await user.click(submit);
  await waitFor(() => expect(upload).toHaveBeenCalledTimes(2));
  expect(upload.mock.calls[0][3]).not.toBe(upload.mock.calls[1][3]);
});

function reviewedAttempt(): CourseAssignment["attempts"][number] {
  return {
    id: attempt,
    user_id: student,
    display_name: "Fictional learner",
    team_title: null,
    attempt_no: 1,
    file_version_id: fileVersion,
    file_name: "fixture.pdf",
    submitted_at: dueAt,
    rubric: data.rubric,
    review: {
      version: 1,
      state: "released",
      scores: [8],
      feedback: "Clear evidence",
      private_note: null,
    },
  };
}

it("opens the exact assignment feedback link in grace with no mutation controls or private notes", async () => {
  data.attempts = [reviewedAttempt()];
  mount(
    false,
    true,
    "Australia/Brisbane",
    false,
    `/courses/${course}/workspace?assignment=${assignment}#course-submissions`,
  );
  expect(await screen.findByText("Clear evidence")).toBeVisible();
  expect(rpc).toHaveBeenCalledWith("course_assignments", {
    p_run_id: course,
    p_assignment_id: assignment,
    p_offset: 0,
  });
  expect(screen.getByText("8 / 8 points")).toBeVisible();
  expect(screen.queryByText("Private course-staff note")).toBeNull();
  expect(screen.queryByRole("button", { name: "Submit file" })).toBeNull();
});

it("lets the learner browse visible assignments after the linked result becomes unavailable", async () => {
  const reads = rpc.getMockImplementation()!;
  rpc.mockImplementation(async (name, args) =>
    args.p_assignment_id
      ? { data: null, error: { code: "42501" } }
      : reads(name, args),
  );
  mount(
    false,
    false,
    "Australia/Brisbane",
    false,
    `/courses/${course}/workspace?assignment=${assignment}#course-submissions`,
  );
  fireEvent.click(
    await screen.findByRole("button", { name: "Choose assignment" }),
  );
  expect(
    await screen.findByRole("combobox", { name: "Choose assignment" }),
  ).toHaveValue("");
  expect(rpc).toHaveBeenLastCalledWith("course_assignments", {
    p_run_id: course,
    p_assignment_id: null,
    p_offset: 0,
  });
});

it("keeps released feedback released when a reviewer corrects the text", async () => {
  canManage = true;
  data.can_submit = false;
  data.attempts = [reviewedAttempt()];
  mount(true);
  await selectAssignment();

  expect(screen.getByLabelText("Visibility")).toHaveValue("released");
  fireEvent.change(screen.getByLabelText("Feedback for the participant"), {
    target: { value: "Clear evidence with one clarification." },
  });
  fireEvent.click(screen.getByRole("button", { name: "Save feedback" }));
  await waitFor(() =>
    expect(rpc).toHaveBeenCalledWith("course_assignment_action", {
      p_run_id: course,
      p_assignment_id: assignment,
      p_action: "review",
      p_payload: {
        attempt_id: attempt,
        feedback: "Clear evidence with one clarification.",
        private_note: "",
        scores: [8],
        state: "released",
      },
      p_expected_version: 1,
    }),
  );
});

it("retains a review draft on refresh but saves only after explicit adoption of the newer review", async () => {
  canManage = true;
  data.can_submit = false;
  const first = reviewedAttempt();
  data.attempts = [first];
  mount(true);
  await selectAssignment();
  fireEvent.change(screen.getByLabelText("Feedback for the participant"), {
    target: { value: "Unsaved clarification" },
  });
  data = {
    ...data,
    attempts: [
      {
        ...first,
        review: {
          ...first.review!,
          version: 2,
          state: "revision_requested",
          scores: [0],
          feedback: "Concurrent feedback",
          private_note: "New staff note",
        },
      },
    ],
  };
  fireEvent.click(screen.getByRole("button", { name: "Refresh course" }));
  await screen.findByText("Concurrent feedback", { selector: "p" });
  expect(screen.getByLabelText("Feedback for the participant")).toHaveValue(
    "Unsaved clarification",
  );
  const save = screen.getByRole("button", { name: "Save feedback" });
  expect(save).toBeDisabled();
  fireEvent.submit(save.closest("form")!);
  expect(
    rpc.mock.calls.some(([name]) => name === "course_assignment_action"),
  ).toBe(false);

  fireEvent.click(
    screen.getByRole("button", { name: "Use latest saved feedback" }),
  );
  expect(screen.getByLabelText("Feedback for the participant")).toHaveValue(
    "Concurrent feedback",
  );
  expect(screen.getByLabelText("Visibility")).toHaveValue("revision_requested");
  expect(screen.getByLabelText("Evidence")).toHaveValue("0");
  fireEvent.change(screen.getByLabelText("Private course-staff note"), {
    target: { value: "New staff note plus clarification" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Save feedback" }));
  await waitFor(() =>
    expect(rpc).toHaveBeenCalledWith("course_assignment_action", {
      p_run_id: course,
      p_assignment_id: assignment,
      p_action: "review",
      p_payload: {
        attempt_id: attempt,
        feedback: "Concurrent feedback",
        private_note: "New staff note plus clarification",
        scores: [0],
        state: "revision_requested",
      },
      p_expected_version: 2,
    }),
  );
});

it("requires unique rubric names, a zero floor and ascending levels", () => {
  expect(rubricIsOrdered(data.rubric)).toBe(true);
  expect(
    rubricIsOrdered([
      ...data.rubric,
      { ...data.rubric[0], label: " evidence " },
    ]),
  ).toBe(false);
  expect(
    rubricIsOrdered([
      { ...data.rubric[0], levels: [...data.rubric[0].levels].reverse() },
    ]),
  ).toBe(false);
});

it("blocks an ambiguous deadline and requires review before writing over a newer extension", async () => {
  const result = () => ({
    can_manage: true,
    assignments: [
      {
        id: assignment,
        title: data.title,
        due_at: dueAt,
        published_version: 1,
      },
    ],
    detail: structuredClone(data),
  });
  rpc.mockImplementation(async (name, args) =>
    name === "course_assignments"
      ? {
          data: {
            ...result(),
            detail: args.p_assignment_id ? result().detail : null,
          },
          error: null,
        }
      : { data: { id: assignment }, error: null },
  );
  const cache = mount(true, false, "Europe/Berlin");
  await selectAssignment();
  const group = await screen.findByRole("group", {
    name: "Deadline extension",
  });
  const participant = within(group).getByLabelText("Participant");
  const date = within(group).getByLabelText("Deadline (Europe/Berlin)");
  const save = within(group).getByRole("button", { name: "Save extension" });
  fireEvent.change(participant, { target: { value: student } });
  fireEvent.change(date, { target: { value: "2030-10-27T02:30" } });
  expect(save).toBeDisabled();
  expect(screen.getByRole("alert")).toHaveTextContent("occurs exactly once");
  expect(
    rpc.mock.calls.some(([name]) => name === "course_assignment_action"),
  ).toBe(false);

  fireEvent.change(date, { target: { value: "2030-10-27T03:30" } });
  expect(save).toBeEnabled();
  data.extensions = [
    { user_id: student, version: 1, due_at: "2030-10-27T02:00:00Z" },
  ];
  cache.setQueryData(
    ["course-assignments", actor, course, assignment, 0],
    result(),
  );
  expect(
    await screen.findByRole("button", { name: "Load current extension" }),
  ).toBeVisible();
  expect(date).toHaveValue("2030-10-27T03:30");
  expect(save).toBeDisabled();
  fireEvent.click(
    screen.getByRole("button", { name: "Load current extension" }),
  );
  fireEvent.change(date, { target: { value: "2030-10-27T04:30" } });
  fireEvent.click(save);
  await waitFor(() =>
    expect(rpc).toHaveBeenCalledWith("course_assignment_action", {
      p_run_id: course,
      p_assignment_id: assignment,
      p_action: "extend",
      p_payload: { user_id: student, due_at: "2030-10-27T03:30:00.000Z" },
      p_expected_version: 1,
    }),
  );
});

it("retains an edited assignment draft when the saved revision changes", async () => {
  const result = () => ({
    can_manage: true,
    assignments: [
      {
        id: assignment,
        title: data.title,
        due_at: dueAt,
        published_version: 1,
      },
    ],
    detail: structuredClone(data),
  });
  rpc.mockImplementation(async (name, args) => ({
    data:
      name === "course_assignments"
        ? { ...result(), detail: args.p_assignment_id ? result().detail : null }
        : { id: assignment },
    error: null,
  }));
  const cache = mount(true);
  await selectAssignment();
  const title = await screen.findByRole("textbox", {
    name: "Assignment title",
  });
  fireEvent.change(title, { target: { value: "My unsaved draft" } });
  data.version = 2;
  data.title = "Saved from another tab";
  cache.setQueryData(
    ["course-assignments", actor, course, assignment, 0],
    result(),
  );

  const reload = await screen.findByRole("button", {
    name: "Discard edits and load current draft",
  });
  expect(title).toHaveValue("My unsaved draft");
  expect(screen.getByRole("button", { name: "Save draft" })).toBeDisabled();
  expect(
    screen.getByRole("button", { name: "Publish assignment" }),
  ).toBeDisabled();
  expect(
    rpc.mock.calls.some(([name]) => name === "course_assignment_action"),
  ).toBe(false);

  fireEvent.click(reload);
  expect(title).toHaveValue("Saved from another tab");
  expect(screen.getByRole("button", { name: "Save draft" })).toBeEnabled();
});
