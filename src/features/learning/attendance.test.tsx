import { afterEach, beforeEach, expect, it, vi } from "vitest";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, useLocation } from "react-router-dom";
import { AttendancePanel } from "./attendance";
import type { AttendanceStatus } from "./attendance-api";
import type { CourseWorkspace } from "./api";

const fake = vi.hoisted(() => ({
  save: vi.fn(),
  summary: vi.fn(),
  registerRead: vi.fn(),
  saveBatch: vi.fn(),
  attach: vi.fn(),
  upload: vi.fn(),
  uploadAcademy: vi.fn(),
  download: vi.fn(),
  export: vi.fn(),
  register: {
    session_id: "session",
    starts_at: "2026-11-20T09:00:00Z",
    ends_at: "2026-11-20T10:00:00Z",
    time_zone: "Europe/Berlin",
    rows: [
      {
        user_id: "learner",
        name: "Fictional Learner",
        status: null as AttendanceStatus | null,
        arrival_at: null as string | null,
        departure_at: null as string | null,
        note: "",
        version: 0,
      },
    ],
    evidence: [] as {
      id: string;
      resource_id: string | null;
      version_id: string;
      name: string;
      attached_at: string;
    }[],
    history: [],
  },
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    rpc: (...args: unknown[]) => ({ abortSignal: () => fake.summary(...args) }),
  }),
}));
vi.mock("./attendance-api", () => ({
  attendanceSummariesKey: (actor: string) => [
    "course-attendance-summary",
    actor,
  ],
  attendanceRegisterKey: (...parts: string[]) => [
    "attendance-register",
    ...parts,
  ],
  attendanceRegisterQuery: (actor: string, run: string, session: string) => ({
    queryKey: ["attendance-register", actor, run, session],
    queryFn: async () => {
      fake.registerRead(actor, run, session);
      return fake.register;
    },
  }),
  saveAttendance: fake.save,
  saveAttendanceBatch: fake.saveBatch,
  attachAttendancePdf: fake.attach,
}));
vi.mock("../files/api", () => ({
  uploadDocument: fake.upload,
  uploadAcademyAttendancePdf: fake.uploadAcademy,
}));
vi.mock("./api", () => ({
  downloadCourseDocument: fake.download,
  downloadPortalDocument: fake.export,
}));
vi.mock("../../lib/online", () => ({ useOnline: () => true }));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string) => key,
    i18n: { language: "en" },
  }),
}));

const course = {
  id: "run",
  time_zone: "Europe/Berlin",
  lms_enabled: true,
  access: {
    manager: false,
    teacher: true,
    client: false,
    learner: false,
    staff: true,
    lms_enabled: true,
  },
  sessions: [
    {
      id: "session",
      starts_at: "2026-11-20T09:00:00Z",
      ends_at: "2026-11-20T10:00:00Z",
    },
  ],
} as CourseWorkspace;
function CurrentRegisterLocation() {
  const { pathname, search, hash } = useLocation();
  return (
    <span data-testid="register-url" hidden>
      {pathname}
      {search}
      {hash}
    </span>
  );
}
const view = (
  value = course,
  academy?: "active" | "grace",
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } }),
  url = "/courses/run/workspace#course-register",
) =>
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[url]}>
        <AttendancePanel course={value} actor="teacher" academy={academy} />
        <CurrentRegisterLocation />
      </MemoryRouter>
    </QueryClientProvider>,
  );

beforeEach(() => {
  fake.registerRead.mockClear();
  fake.summary.mockReset();
  fake.register.starts_at = new Date(Date.now() - 3_600_000).toISOString();
  fake.register.ends_at = "2026-11-20T10:00:00Z";
  fake.register.rows[0].arrival_at = null;
  fake.register.rows[0].departure_at = null;
  fake.register.rows.splice(1);
  fake.register.rows[0].name = "Fictional Learner";
  fake.register.rows[0].status = null;
  fake.register.rows[0].note = "";
  fake.register.rows[0].version = 0;
  fake.register.evidence = [];
  fake.save
    .mockReset()
    .mockResolvedValue({ status: "present", version: 1, minutes: 60 });
  fake.saveBatch.mockReset().mockResolvedValue(1);
  fake.attach.mockReset().mockResolvedValue({
    id: "evidence",
    resource_id: "resource",
    version_id: "version",
  });
  fake.upload
    .mockReset()
    .mockResolvedValue({ status: "clean", current_version_id: "version" });
  fake.uploadAcademy
    .mockReset()
    .mockResolvedValue({ status: "clean", current_version_id: "version" });
  fake.download.mockReset().mockResolvedValue(undefined);
  fake.export.mockReset().mockResolvedValue(undefined);
});
const testTime = Date.parse("2026-11-20T12:00:00Z");
function scheduledCourse(dates: [string, number, number][]): CourseWorkspace {
  return {
    ...course,
    sessions: dates.map(([id, start, end]) => ({
      ...course.sessions[0],
      id,
      starts_at: new Date(testTime + start * 3_600_000).toISOString(),
      ends_at: new Date(testTime + end * 3_600_000).toISOString(),
    })),
  };
}
it.each([
  {
    label: "the latest class still in progress",
    rows: [
      ["future", 1, 2],
      ["now", -2, 1],
      ["last", -1.5, -1],
      ["older", -3, 1],
    ],
    expected: "now",
  },
  {
    label: "the last completed class before the next uneditable session",
    rows: [
      ["future", 24, 25],
      ["last", -2, -1],
      ["earlier", -4, -3],
    ],
    expected: "last",
  },
  {
    label: "the session ending now across overlapping lessons",
    rows: [
      ["overlap", -4, 0],
      ["later-start", -2, -1],
    ],
    expected: "overlap",
  },
  {
    label: "the earliest upcoming class in a course that has not started",
    rows: [
      ["later", 48, 49],
      ["first", 24, 25],
    ],
    expected: "first",
  },
])(
  "opens $label without querying another session",
  async ({ rows, expected }) => {
    const clock = vi.spyOn(Date, "now").mockReturnValue(testTime);
    try {
      view(scheduledCourse(rows as [string, number, number][]));
      await waitFor(() =>
        expect(fake.registerRead).toHaveBeenCalledExactlyOnceWith(
          "teacher",
          "run",
          expected,
        ),
      );
      expect(screen.getByLabelText("attendanceSession")).toHaveValue(expected);
    } finally {
      clock.mockRestore();
    }
  },
);

it("retains the chosen session in the course URL, restores it on reopen and rejects foreign session IDs", async () => {
  const dates = scheduledCourse([
    ["new", 24, 25],
    ["old", -2, -1],
  ]);
  const clock = vi.spyOn(Date, "now").mockReturnValue(testTime);
  try {
    const path =
      "/courses/run/workspace?view=compact&attendanceSession=foreign#course-register";
    const first = view(dates, undefined, undefined, path);
    await waitFor(() =>
      expect(fake.registerRead).toHaveBeenCalledExactlyOnceWith(
        "teacher",
        "run",
        "old",
      ),
    );
    const picker = screen.getByLabelText("attendanceSession");
    expect(
      within(picker)
        .getAllByRole("option")
        .map((option) => (option as HTMLOptionElement).value),
    ).toEqual(["old", "new"]);
    await userEvent.selectOptions(picker, "new");
    const chosen =
      "/courses/run/workspace?view=compact&attendanceSession=new#course-register";
    expect(screen.getByTestId("register-url")).toHaveTextContent(chosen);
    first.unmount();
    fake.registerRead.mockClear();
    view(dates, undefined, undefined, chosen);
    await waitFor(() =>
      expect(fake.registerRead).toHaveBeenCalledExactlyOnceWith(
        "teacher",
        "run",
        "new",
      ),
    );
    expect(screen.getByLabelText("attendanceSession")).toHaveValue("new");
  } finally {
    clock.mockRestore();
  }
});

it("requires a correction reason and interprets arrival in the course time zone", async () => {
  fake.register.rows[0].version = 2;
  view();
  expect(await screen.findByText("Fictional Learner")).toBeInTheDocument();
  const button = screen.getByRole("button", { name: "attendancepresent" });
  expect(button).toBeDisabled();
  await userEvent.click(screen.getByText("attendanceCorrectionDetails"));
  fireEvent.change(screen.getByLabelText("arrivalTime"), {
    target: { value: "2026-11-20T10:15" },
  });
  await userEvent.type(
    screen.getByLabelText("attendanceCorrectionReason"),
    "Late arrival",
  );
  await userEvent.click(button);
  await waitFor(() =>
    expect(fake.save).toHaveBeenCalledWith(
      "run",
      "session",
      expect.objectContaining({ version: 2 }),
      "present",
      "2026-11-20T09:15:00.000Z",
      null,
      "",
      "Late arrival",
    ),
  );
});
afterEach(cleanup);

it("filters the visible session roster without changing the status totals or discarding a draft", async () => {
  fake.register.rows.push({
    ...fake.register.rows[0],
    user_id: "marked",
    name: "Fictional Marked",
    status: "excused",
    version: 1,
  });
  view();
  const user = userEvent.setup();
  const totals = await screen.findByRole("list", { name: "attendanceCounts" });
  expect(within(totals).getByText("attendanceunmarked: 1")).toBeVisible();
  expect(within(totals).getByText("attendanceexcused: 1")).toBeVisible();
  await user.click(screen.getByText("attendanceRowDetails"));
  const note = within(
    screen.getByRole("heading", { name: "Fictional Learner" }).closest("li")!,
  ).getByLabelText("attendanceNote");
  await user.type(note, "Unsaved note");
  await user.click(screen.getByText("attendanceFilters"));
  const filter = screen.getByLabelText("attendanceFilterStatus");
  await user.selectOptions(filter, "excused");
  expect(
    screen.queryByRole("heading", { name: "Fictional Learner" }),
  ).toBeNull();
  expect(
    screen.getByRole("heading", { name: "Fictional Marked" }),
  ).toBeVisible();
  expect(within(totals).getByText("attendanceunmarked: 1")).toBeVisible();
  await user.selectOptions(filter, "all");
  expect(note).toBeVisible();
  expect(note).toHaveValue("Unsaved note");
  await user.type(screen.getByLabelText("attendanceFilterName"), "MARKED");
  expect(
    screen.queryByRole("heading", { name: "Fictional Learner" }),
  ).toBeNull();
  expect(
    screen.getByRole("heading", { name: "Fictional Marked" }),
  ).toBeVisible();
  expect(fake.save).not.toHaveBeenCalled();
});

it("reviews and commits only the visible unmarked rows which have no existing attendance entry", async () => {
  fake.register.rows.push(
    {
      ...fake.register.rows[0],
      user_id: "reported",
      name: "Fictional Learner reported",
      version: 2,
    },
    {
      ...fake.register.rows[0],
      user_id: "already-marked",
      name: "Fictional Learner present",
      status: "present",
      version: 1,
    },
    {
      ...fake.register.rows[0],
      user_id: "filtered-out",
      name: "Another participant",
    },
  );
  fake.saveBatch.mockImplementation(async () => {
    fake.register = {
      ...fake.register,
      rows: [
        { ...fake.register.rows[0], status: "excused", version: 1 },
        ...fake.register.rows.slice(1),
      ],
    };
    return 1;
  });
  view();
  const user = userEvent.setup();
  await user.click(await screen.findByText("attendanceFilters"));
  await user.type(
    await screen.findByLabelText("attendanceFilterName"),
    "learner",
  );
  const filter = screen.getByLabelText("attendanceFilterStatus");
  await user.selectOptions(filter, "unmarked");
  await user.selectOptions(
    screen.getByLabelText("attendanceBulkStatus"),
    "excused",
  );
  const review = () =>
    user.click(screen.getByRole("button", { name: "attendanceBulkReview" }));
  await review();
  let dialog = within(
    screen.getByRole("dialog", { name: "attendanceBulkReview" }),
  );
  expect(dialog.getByText("Fictional Learner", { exact: true })).toBeVisible();
  expect(dialog.queryByText("Fictional Learner reported")).toBeNull();
  expect(dialog.queryByText("Fictional Learner present")).toBeNull();
  expect(dialog.queryByText("Another participant")).toBeNull();
  await user.click(dialog.getByRole("button", { name: "enrolmentCancel" }));
  expect(fake.saveBatch).not.toHaveBeenCalled();
  await review();
  dialog = within(screen.getByRole("dialog", { name: "attendanceBulkReview" }));
  await user.click(
    dialog.getByRole("button", { name: "attendanceImportConfirm" }),
  );
  expect(await screen.findByText("attendanceImportSaved")).toBeVisible();
  expect(fake.saveBatch).toHaveBeenCalledExactlyOnceWith("run", "session", [
    {
      user_id: "learner",
      status: "excused",
      arrival_at: null,
      departure_at: null,
      note: "",
      reason: "",
      expected_version: 0,
    },
  ]);
  expect(
    within(screen.getByRole("list", { name: "attendanceCounts" })).getByText(
      "attendanceexcused: 1",
    ),
  ).toBeVisible();
  expect(filter.closest("details")).not.toHaveAttribute("open");
  expect(filter).toHaveValue("unmarked");
  expect(screen.getByLabelText("attendanceSession")).toHaveFocus();
});

it("rejects a stale bulk review locally after another editor marks a reviewed participant", async () => {
  const client = new QueryClient();
  view(course, undefined, client);
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "attendanceBulkReview" }),
  );
  const dialog = within(screen.getByRole("dialog"));
  const confirm = dialog.getByRole("button", {
    name: "attendanceImportConfirm",
  });
  expect(confirm).toBeEnabled();
  act(() => {
    client.setQueryData(["attendance-register", "teacher", "run", "session"], {
      ...fake.register,
      rows: [{ ...fake.register.rows[0], version: 1, status: "present" }],
    });
  });
  expect(await dialog.findByRole("alert")).toHaveTextContent(
    "attendanceBulkChanged",
  );
  expect(confirm).toBeDisabled();
  await user.click(confirm);
  expect(fake.saveBatch).not.toHaveBeenCalled();
});

it("refreshes summary pages only for the affected course after a bulk mark", async () => {
  const client = new QueryClient();
  const prefix = ["course-attendance-summary", "teacher"];
  const first = [...prefix, "run", null];
  const next = [...prefix, "run", "cursor"];
  const other = [...prefix, "other", null];
  for (const key of [first, next, other]) client.setQueryData(key, {});
  view(course, undefined, client);
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "attendanceBulkReview" }),
  );
  await user.click(
    within(screen.getByRole("dialog")).getByRole("button", {
      name: "attendanceImportConfirm",
    }),
  );
  expect(await screen.findByText("attendanceImportSaved")).toBeVisible();
  expect(client.getQueryState(first)?.isInvalidated).toBe(true);
  expect(client.getQueryState(next)?.isInvalidated).toBe(true);
  expect(client.getQueryState(other)?.isInvalidated).toBe(false);
});

it("refreshes the register after a bulk version conflict without claiming success", async () => {
  fake.saveBatch.mockRejectedValue({ code: "PT409" });
  view();
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "attendanceBulkReview" }),
  );
  await user.click(
    within(screen.getByRole("dialog")).getByRole("button", {
      name: "attendanceImportConfirm",
    }),
  );
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "attendanceBulkChanged",
  );
  expect(screen.queryByText("attendanceImportSaved")).toBeNull();
  expect(fake.saveBatch).toHaveBeenCalledTimes(1);
});

it("announces the confirmed status and keeps keyboard focus on the participant's register row", async () => {
  fake.save.mockImplementation(async () => {
    fake.register = {
      ...fake.register,
      rows: [{ ...fake.register.rows[0], status: "present", version: 1 }],
    };
    return { status: "present", version: 1, minutes: 60 };
  });
  view(course, "active");
  const heading = await screen.findByRole("heading", {
    name: "Fictional Learner",
  });
  const actions = within(
    screen.getByRole("group", { name: "Fictional Learner" }),
  );
  actions.getByRole("button", { name: "attendancepresent" }).focus();
  await userEvent.keyboard("{Enter}");

  await waitFor(() => expect(heading).toHaveFocus());
  expect(screen.getByRole("status")).toHaveTextContent(
    "attendanceCurrent: attendancepresent",
  );
  expect(screen.getByLabelText("attendanceCorrectionReason")).toHaveValue("");
});

it("labels an enrolled participant whose displayed name is unavailable", async () => {
  fake.register.rows[0].name = " ";
  view(course, "active");
  expect(
    await screen.findByRole("heading", {
      name: "attendanceUnnamedParticipant",
    }),
  ).toBeVisible();
  expect(
    screen.getByRole("group", { name: "attendanceUnnamedParticipant" }),
  ).toBeVisible();
});

it("allows only confirmed manual academy edits and blocks repeat submissions after a version conflict", async () => {
  fake.save.mockRejectedValue({ code: "PT409", message: "Attendance changed" });
  view(course, "active");
  expect(await screen.findByText("Fictional Learner")).toBeVisible();
  await userEvent.click(screen.getByText("attendanceSessionTools"));
  expect(screen.getByLabelText("attendancePdfLabel")).toBeVisible();
  expect(screen.getByText("attendanceImport")).toBeVisible();
  await userEvent.click(
    screen.getByRole("button", { name: "attendancepresent" }),
  );
  expect(await screen.findByText("attendanceChanged")).toBeVisible();
  expect(
    screen.getByRole("button", { name: "attendancepresent" }),
  ).toBeDisabled();
  expect(screen.getByRole("button", { name: "refresh" })).toBeVisible();
  expect(fake.save).toHaveBeenCalledExactlyOnceWith(
    "run",
    "session",
    expect.objectContaining({ user_id: "learner", version: 0 }),
    "present",
    null,
    null,
    "",
    "",
  );
});

// A register refresh from another editor must neither lose local input nor
// allow it to replace a revision that was never reviewed.
it("preserves a manual draft when a newer attendance row is confirmed", async () => {
  const client = new QueryClient();
  view(course, "active", client);
  await userEvent.click(await screen.findByText("attendanceRowDetails"));
  const note = await screen.findByLabelText("attendanceNote");
  await userEvent.type(note, "My unsaved note");

  const updated = {
    ...fake.register,
    rows: [
      {
        ...fake.register.rows[0],
        status: "excused",
        note: "Confirmed note",
        version: 1,
      },
    ],
  };
  act(() =>
    client.setQueryData(
      ["attendance-register", "teacher", "run", "session"],
      updated,
    ),
  );

  expect(await screen.findByText("attendanceDraftOutdated")).toBeVisible();
  expect(note).toHaveValue("My unsaved note");
  expect(note).toHaveAttribute("readonly");
  expect(
    screen.getByRole("button", { name: "attendancepresent" }),
  ).toBeDisabled();
  expect(fake.save).not.toHaveBeenCalled();

  await userEvent.click(
    screen.getByRole("button", { name: "attendanceDiscardOutdatedDraft" }),
  );
  expect(note).toHaveValue("Confirmed note");
  expect(note).not.toHaveAttribute("readonly");
  await userEvent.type(
    screen.getByLabelText("attendanceCorrectionReason"),
    "Verified",
  );
  await userEvent.click(
    screen.getByRole("button", { name: "attendanceabsent" }),
  );
  expect(fake.save).toHaveBeenCalledExactlyOnceWith(
    "run",
    "session",
    expect.objectContaining({ version: 1 }),
    "absent",
    null,
    null,
    "Confirmed note",
    "Verified",
  );
});

it("renders the register and its notes without academy writes during grace", async () => {
  fake.register.rows[0].status = "excused";
  fake.register.rows[0].note = "Fictional retained note";
  view(course, "grace");
  expect(await screen.findByText("Fictional Learner")).toBeVisible();
  expect(screen.getByText(/Fictional retained note/)).toBeVisible();
  expect(
    screen.queryByRole("button", { name: "attendancepresent" }),
  ).toBeNull();
  expect(screen.queryByText("attendanceImport")).toBeNull();
  expect(
    screen.queryByRole("button", { name: "attendanceBulkReview" }),
  ).toBeNull();
  expect(screen.queryByRole("textbox")).toBeNull();
  expect(document.querySelector('input[type="file"]')).toBeNull();
  expect(fake.save).not.toHaveBeenCalled();
  await userEvent.click(
    screen.getByRole("button", { name: "attendanceExportCsv" }),
  );
  await waitFor(() =>
    expect(fake.export).toHaveBeenCalledWith(
      { kind: "attendance", id: "session", format: "csv" },
      expect.stringMatching(/^attendance-\d{4}-\d{2}-\d{2}-session\.csv$/),
    ),
  );
});

it("requests a protected PDF for the selected register and reports a denied download", async () => {
  fake.export.mockRejectedValue(new Error("course_document_unavailable"));
  view(course, "active");
  await userEvent.click(
    await screen.findByRole("button", { name: "attendanceExportPdf" }),
  );
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "attendanceExportFailed",
  );
  expect(fake.export).toHaveBeenCalledWith(
    { kind: "attendance", id: "session", format: "pdf" },
    expect.stringMatching(/^attendance-\d{4}-\d{2}-\d{2}-session\.pdf$/),
  );
});

it.each([undefined, "active"] as const)(
  "does not offer %s register changes before the session starts",
  async (academy) => {
    fake.register.starts_at = new Date(Date.now() + 3_600_000).toISOString();
    view(course, academy);
    expect(await screen.findByText("Fictional Learner")).toBeVisible();
    expect(
      screen.queryByRole("button", { name: "attendancepresent" }),
    ).toBeNull();
    expect(screen.queryByText("attendanceImport")).toBeNull();
    expect(
      screen.queryByRole("button", { name: "attendanceBulkReview" }),
    ).toBeNull();
  },
);

it("refreshes an open internal register when the session starts", async () => {
  vi.useFakeTimers();
  try {
    fake.register.starts_at = new Date(Date.now() + 30_000).toISOString();
    view();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(50);
    });
    expect(screen.getByText("Fictional Learner")).toBeVisible();
    expect(
      screen.queryByRole("button", { name: "attendancepresent" }),
    ).toBeNull();

    await act(async () => {
      await vi.advanceTimersByTimeAsync(30_010);
    });
    expect(
      screen.getByRole("button", { name: "attendancepresent" }),
    ).toBeVisible();
  } finally {
    cleanup();
    vi.useRealTimers();
  }
});

it.each(["csv", "pdf"] as const)(
  "exports the exact internal register as %s",
  async (format) => {
    view();
    await userEvent.click(
      await screen.findByRole("button", {
        name: format === "csv" ? "attendanceExportCsv" : "attendanceExportPdf",
      }),
    );
    expect(fake.export).toHaveBeenCalledWith(
      { kind: "attendance_session", id: "session", format },
      expect.stringMatching(
        `^attendance-\\d{4}-\\d{2}-\\d{2}-session\\.${format}$`,
      ),
    );
  },
);

it("excludes participant-only viewers from the register", () => {
  view({
    ...course,
    access: { ...course.access, teacher: false, staff: false, learner: true },
  });
  expect(screen.queryByLabelText("sessionRegister")).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "attendanceExportPdf" }),
  ).toBeNull();
});
it("marks an enrolled learner in one click and confirms the API response", async () => {
  view();
  expect(await screen.findByText("Fictional Learner")).toBeInTheDocument();
  await userEvent.click(
    screen.getByRole("button", { name: "attendancepresent" }),
  );
  await waitFor(() =>
    expect(fake.save).toHaveBeenCalledWith(
      "run",
      "session",
      expect.objectContaining({ user_id: "learner", version: 0 }),
      "present",
      null,
      null,
      "",
      "",
    ),
  );
});
it("uploads a PDF through the checked file path before attaching its exact version", async () => {
  view();
  await screen.findByText("Fictional Learner");
  const file = new File(["%PDF-1.7 fictional"], "roster.pdf", {
    type: "application/pdf",
  });
  await userEvent.upload(screen.getByLabelText("attendancePdfLabel"), file);
  await userEvent.click(
    screen.getByRole("button", { name: "attendanceAttachPdf" }),
  );
  await waitFor(() =>
    expect(fake.upload).toHaveBeenCalledWith(file, {
      scope: "personal",
      kind: "material",
    }),
  );
  expect(fake.attach).toHaveBeenCalledWith("run", "session", "version");
});

it("requires an unambiguous local attendance time on a daylight saving transition", async () => {
  view();
  await screen.findByText("Fictional Learner");
  const input = screen.getByLabelText("arrivalTime");
  const button = screen.getByRole("button", { name: "attendancepresent" });
  for (const value of ["2026-03-29T02:25", "2026-10-25T02:25"]) {
    fireEvent.change(input, { target: { value } });
    await userEvent.click(button);
    expect(await screen.findByText("attendanceInvalidTime")).toBeVisible();
  }
  expect(fake.save).not.toHaveBeenCalled();
});

it("retries attaching the scanner-confirmed academy PDF to its exact session without reupload", async () => {
  const user = userEvent.setup();
  fake.attach
    .mockRejectedValueOnce(new Error("temporary"))
    .mockResolvedValueOnce({
      id: "attendance-evidence",
      resource_id: null,
      version_id: "version",
    });
  view(course, "active");
  const pdf = new File(["%PDF-1.7 fictional"], "Fictional roll call.pdf", {
    type: "application/pdf",
  });
  await user.click(await screen.findByText("attendanceSessionTools"));
  await user.upload(await screen.findByLabelText("attendancePdfLabel"), pdf);
  await user.click(screen.getByRole("button", { name: "attendanceAttachPdf" }));
  expect(await screen.findByText("attendancePdfFailed")).toBeVisible();
  await user.click(screen.getByRole("button", { name: "attendanceAttachPdf" }));
  await waitFor(() =>
    expect(fake.attach.mock.calls).toEqual([
      ["run", "session", "version"],
      ["run", "session", "version"],
    ]),
  );
  expect(fake.uploadAcademy).toHaveBeenCalledExactlyOnceWith(
    pdf,
    "session",
    expect.any(String),
  );
  expect(fake.upload).not.toHaveBeenCalled();
});

it("reads exact academy evidence in grace without offering file writes", async () => {
  const user = userEvent.setup();
  fake.register.evidence = [
    {
      id: "attendance-evidence",
      resource_id: null,
      version_id: "version",
      name: "Scanned roll call.pdf",
      attached_at: "2026-11-20T09:00:00Z",
    },
  ];
  view(course, "grace");
  await user.click(await screen.findByText("attendanceSessionTools"));
  expect(await screen.findByText(/Scanned roll call.pdf/)).toBeVisible();
  expect(screen.queryByLabelText("attendancePdfLabel")).toBeNull();
  await user.click(screen.getByRole("button", { name: "download" }));
  expect(fake.export).toHaveBeenCalledExactlyOnceWith(
    { kind: "attendance_evidence", id: "attendance-evidence" },
    "Scanned roll call.pdf",
  );
  expect(fake.download).not.toHaveBeenCalled();
});

it("records arrival and departure at each click, preserving the exact first instant and existing note", async () => {
  const arrival = new Date(Date.now() - 5418).toISOString();
  const departure = new Date().toISOString();
  fake.register.ends_at = new Date(Date.now() + 3_600_000).toISOString();
  fake.register.rows[0].note = "Fictional note";
  fake.save.mockImplementation(
    async (_run, _session, row, status, arrived, left) => {
      fake.register = {
        ...fake.register,
        rows: [
          {
            ...row,
            status,
            arrival_at: arrived,
            departure_at: left,
            version: row.version + 1,
          },
        ],
      };
      return { version: row.version + 1, minutes: 60, status };
    },
  );
  view();
  const arrive = await screen.findByRole("button", {
    name: "attendanceArrivedNow",
  });
  const clock = vi
    .spyOn(Date.prototype, "toISOString")
    .mockReturnValueOnce(arrival);
  fireEvent.click(arrive);
  await waitFor(() => expect(fake.save).toHaveBeenCalledTimes(1));
  expect(fake.save.mock.calls[0].slice(3)).toEqual([
    "present",
    arrival,
    null,
    "Fictional note",
    "attendanceArrivalReason",
  ]);
  const leave = screen.getByRole("button", { name: "attendanceDepartedNow" });
  await waitFor(() => expect(leave).toBeEnabled());
  clock.mockReturnValueOnce(departure);
  fireEvent.click(leave);
  await waitFor(() => expect(fake.save).toHaveBeenCalledTimes(2));
  expect(fake.save.mock.calls[1].slice(3)).toEqual([
    "present",
    arrival,
    departure,
    "Fictional note",
    "attendanceDepartureReason",
  ]);
  clock.mockRestore();
});

it("loads the scoped class totals on demand and hides unauthorised continuation data", async () => {
  const userId = "e27cc742-a673-4ca7-97c5-2e55a719aa1d";
  fake.summary
    .mockResolvedValueOnce({
      data: {
        class_name: "Fictional virtual class",
        course_count: 2,
        next_after: userId,
        rows: [
          {
            user_id: userId,
            name: "Fictional Class Learner",
            present: 3,
            absent: 1,
            excused: 1,
            minutes: 219,
          },
        ],
      },
      error: null,
    })
    .mockResolvedValueOnce({ data: null, error: { code: "42501" } });
  view();
  expect(fake.summary).not.toHaveBeenCalled();
  const summary = await screen.findByText("attendanceSummary");
  const details = summary.closest("details")!;
  details.open = true;
  fireEvent(details, new Event("toggle"));
  const row = await screen.findByRole("row", {
    name: /Fictional Class Learner/,
  });
  expect(within(row).getByRole("cell", { name: "219" })).toBeVisible();
  expect(fake.summary).toHaveBeenCalledWith("course_attendance_summary", {
    p_run_id: "run",
    p_after_user_id: null,
  });
  await userEvent.click(
    screen.getByRole("button", { name: "attendanceSummaryNext" }),
  );
  await screen.findByRole("alert");
  expect(fake.summary).toHaveBeenLastCalledWith("course_attendance_summary", {
    p_run_id: "run",
    p_after_user_id: userId,
  });
  expect(row).not.toBeInTheDocument();
});

it("locks the submitted attendance fields until a slow response and keeps the notes on failure", async () => {
  let reject!: (reason: Error) => void;
  fake.save.mockImplementationOnce(
    () =>
      new Promise((_, fail) => {
        reject = fail;
      }),
  );
  view();
  const note = await screen.findByLabelText("attendanceNote");
  fireEvent.change(note, { target: { value: "Unsaved fictional note" } });
  fireEvent.click(screen.getByRole("button", { name: "attendancepresent" }));
  await waitFor(() => expect(note).toBeDisabled());
  expect(screen.getByLabelText("arrivalTime")).toBeDisabled();
  expect(screen.getByLabelText("departureTime")).toBeDisabled();

  await act(async () => reject(new Error("Fictional connection failure")));
  await screen.findByText("attendanceSaveFailed");
  expect(note).toBeEnabled();
  expect(note).toHaveValue("Unsaved fictional note");
});
