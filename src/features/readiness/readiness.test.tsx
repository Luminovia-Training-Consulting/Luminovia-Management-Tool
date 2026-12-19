/** Mocked component/adapter regressions for readiness. Real authentication, PostgreSQL, scanner and browser acceptance are exercised by the separate isolated integration suites. */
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
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import { CourseReadinessPage } from "./readiness";
import type { CourseReadiness } from "./api";

const state = vi.hoisted(() => ({
  rpc: vi.fn(),
  online: true,
  internalLms: true as boolean | undefined,
  roles: [] as string[],
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    rpc: state.rpc,
    from: () => ({
      select: () => ({
        eq: async () => ({
          data: state.roles.map((role) => ({ role })),
          error: null,
        }),
      }),
    }),
  }),
}));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({
    session: { user: { id: "e8000000-0000-4000-8000-000000000002" } },
  }),
}));
vi.mock("../learning/platform-lms-access", () => ({
  useInternalLmsAvailability: () => state.internalLms,
}));
vi.mock("../../lib/online", () => ({
  useOnline: () => state.online,
  requireOnline: () => {
    if (!state.online) throw new Error("offline");
  },
}));
const run = "e8000000-0000-4000-8000-000000000010",
  teacher = "e8000000-0000-4000-8000-000000000002",
  task = "e8000000-0000-4000-8000-000000000011";

function course(): CourseReadiness {
  return {
    id: run,
    title: "Fictional readiness course <script>literal</script>",
    organisation_name: "Fictional organisation",
    time_zone: "Europe/Berlin",
    delivery_type: "online",
    venue: "",
    meeting_url: "https://meeting.example.invalid/course",
    starts_at: "2039-01-01T08:00:00Z",
    ends_at: "2039-01-02T09:00:00Z",
    status: "attention_required",
    percentage: 75,
    applicable_count: 4,
    completed_count: 3,
    can_manage: true,
    can_acknowledge: true,
    prepared_days: [
      {
        lecturer_id: teacher,
        display_name: "Fictional teacher",
        day: "2039-01-01",
        schedule_key: "a".repeat(32),
        prepared: false,
      },
    ],

    settings: {
      version: 3,
      materials_required: false,
      customer_required: false,
      contact_required: false,
      agreement_required: false,
      instructions_required: true,
      instructions: "Fictional authored <script> text",
      instruction_version: 4,
      meeting_url: "https://meeting.example.invalid/course",
      preparation_deadline: null,
      sessions_confirmed: true,
    },
    checks: [
      {
        code: "instructions",
        applicable: true,
        complete: false,
        blocking: false,
        responsible: "lecturer",
        href: null,
      },
      {
        code: "materials",
        applicable: false,
        complete: false,
        blocking: false,
        responsible: "management",
        href: "/files",
      },
    ],
    tasks: [],
    lecturers: [
      { id: teacher, display_name: "Fictional teacher", acknowledged: false },
    ],
    responsible_people: [{ id: teacher, display_name: "Fictional teacher" }],
    documents: [],
    jobs: [],
    as_of: "2026-11-16T04:00:00Z",
  };
}

let data: CourseReadiness[];
const clients: QueryClient[] = [];

function response(value: unknown, error: unknown = null) {
  return Object.assign(Promise.resolve({ data: value, error }), {
    abortSignal() {
      return this;
    },
  });
}

function examNavigation(premium: boolean, required = false) {
  return response({
    access: {
      manager: true,
      teacher: true,
      learner: false,
      client: false,
      staff: true,
    },
    lms_enabled: premium,
    ended: false,
    has_sessions: true,
    exam_required: required,
  });
}

function mount(
  entry: string | { pathname: string; state: unknown } = `/readiness/${run}`,
) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  clients.push(client);
  return render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[entry]}>
        <Routes>
          <Route path="/lms" element={<CourseReadinessPage />} />
          <Route path="/readiness" element={<CourseReadinessPage />} />
          <Route path="/readiness/:id" element={<CourseReadinessPage />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

it.each([
  [true, "#course-schedule"],
  [false, "#course-overview"],
])(
  "opens the relevant delivery section for company mode %s",
  async (company, section) => {
    data[0].company_preparation = company;
    data[0].can_manage = !company;
    data[0].checks = [
      {
        code: "delivery",
        applicable: true,
        complete: false,
        blocking: false,
        responsible: company ? "company" : "management",
        href: `/courses/${run}/workspace#course-overview`,
      },
    ];
    mount();
    if (company) {
      expect(
        await screen.findByRole("link", {
          name: "Unterrichtsort oder Meeting öffnen",
        }),
      ).toHaveAttribute("href", `/courses/${run}/workspace${section}`);
    } else {
      const button = await screen.findByRole("button", {
        name: "Unterrichtsort oder Meeting öffnen",
      });
      await userEvent.click(button);
      const dialog = await screen.findByRole("dialog", {
        name: "Vorbereitung konfigurieren",
      });
      expect(
        within(dialog).getByLabelText("Online-Meeting (HTTPS)"),
      ).toBeVisible();
      expect(
        within(dialog).getByLabelText("Lehrmaterialien sind erforderlich"),
      ).toBeInTheDocument();
      expect(
        within(dialog).getByLabelText("Unternehmen ist erforderlich"),
      ).toBeInTheDocument();
      expect(
        within(dialog).getByLabelText("Unternehmenskontakt ist erforderlich"),
      ).toBeInTheDocument();
      expect(
        within(dialog).getByLabelText(
          "Dokumentierte Vereinbarung ist erforderlich",
        ),
      ).toBeInTheDocument();
      expect(
        within(dialog).getByLabelText(
          "Bestätigung der Kurshinweise ist erforderlich",
        ),
      ).toBeInTheDocument();
    }
  },
);

it.each([
  { company: true, available: false },
  { company: false, available: false },
  { company: true, available: undefined },
])(
  "opens core course delivery for company=$company while LMS is $available",
  async ({ company, available }) => {
    state.internalLms = available;
    data[0].company_preparation = company;
    data[0].can_manage = false;
    data[0].checks = [
      {
        code: "delivery",
        applicable: true,
        complete: false,
        blocking: true,
        responsible: company ? "company" : "management",
        href: `/courses/${run}/workspace#course-overview`,
      },
    ];
    mount();
    expect(
      await screen.findByRole("link", {
        name: "Unterrichtsort oder Meeting öffnen",
      }),
    ).toHaveAttribute("href", `/courses?run=${run}`);
  },
);

it("normalizes retired company contact links directly to core courses", async () => {
  data[0].company_preparation = true;
  data[0].can_manage = false;
  data[0].checks = [
    {
      code: "contact",
      applicable: true,
      complete: false,
      blocking: true,
      responsible: "company",
      href: `/client?company=${run}#company-dispatch`,
    },
  ];
  mount();
  expect(
    await screen.findByRole("link", {
      name: "Kurskontakt bearbeiten",
    }),
  ).toHaveAttribute("href", "/courses");
});

beforeEach(async () => {
  data = [course()];
  state.online = true;
  state.internalLms = true;
  state.roles = [];
  state.rpc.mockReset();
  state.rpc.mockImplementation((name) => {
    if (name === "session_directory") return response([...state.roles]);
    if (name === "course_workspace_navigation") return examNavigation(true);
    if (name === "course_workspace_entitlement")
      return response({ lms_enabled: true });
    if (name === "course_readiness_overview")
      return response(
        data.map((item) => ({
          id: item.id,
          title: item.title,
          organisation_name: item.organisation_name,
          time_zone: item.time_zone,
          starts_at: item.starts_at,
          ends_at: item.ends_at,
          as_of: item.as_of,
          status: item.status,
          percentage: item.percentage,
          completed_count: item.completed_count,
          applicable_count: item.applicable_count,
          checks: item.checks,
          preparation_deadline: item.settings.preparation_deadline,
          is_mine: item.lecturers.some(({ id }) => id === teacher),
        })),
      );
    return response(name === "course_readiness" ? structuredClone(data) : run);
  });
  await i18n.changeLanguage("de");
});
it("keeps the readiness filters in place while asking the server for ended courses", async () => {
  mount("/readiness");
  await screen.findByRole("link", { name: data[0].title });
  expect(state.rpc).toHaveBeenCalledWith("course_readiness_overview", {
    p_include_past: false,
  });
  const user = userEvent.setup();
  await user.click(
    screen.getByText("Filter", { selector: "summary", exact: true }),
  );
  const includePast = screen.getByRole("checkbox", {
    name: "Beendete Kurse anzeigen",
  });
  await user.click(includePast);
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith("course_readiness_overview", {
      p_include_past: true,
    }),
  );
  expect(includePast).toBeChecked();
  expect(includePast).toHaveFocus();
  expect(state.rpc).not.toHaveBeenCalledWith(
    "course_readiness",
    expect.anything(),
  );
});

it("keeps the exact management JSON action in a keyboard disclosure outside the status filters", async () => {
  state.roles = ["management"];
  mount();
  const user = userEvent.setup();
  const filters = await screen.findByRole("group", {
    name: "Anforderungen filtern",
  });
  const open = within(filters).getByRole("button", { name: "Offen" });
  await user.click(open);
  const tools = await screen.findByText("Weitere Aktionen", {
    selector: "summary",
  });
  expect(within(filters).queryByText("Weitere Aktionen")).toBeNull();
  expect(
    screen.queryByRole("link", { name: "Vorbereitung per JSON bearbeiten" }),
  ).not.toBeInTheDocument();
  await user.click(tools);
  const json = await screen.findByRole("link", {
    name: "Vorbereitung per JSON bearbeiten",
  });
  expect(json).toHaveAttribute(
    "href",
    `/admin/platform/json?kind=course_readiness&id=${run}`,
  );
  await user.tab();
  expect(json).toHaveFocus();
  await user.keyboard("{Escape}");
  expect(json).not.toBeVisible();
  expect(tools.closest("details")).not.toHaveAttribute("open");
  expect(open).toHaveAttribute("aria-pressed", "true");
});

it("keeps the preparation JSON editor out of the company checklist", async () => {
  state.roles = ["client"];
  data[0].company_preparation = true;
  mount();
  await screen.findByRole("heading", { name: data[0].title });
  expect(
    screen.queryByText("Weitere Aktionen", { selector: "summary" }),
  ).toBeNull();
  expect(
    screen.queryByRole("link", { name: "Vorbereitung per JSON bearbeiten" }),
  ).toBeNull();
});
afterEach(() => {
  cleanup();
  clients.forEach((client) => client.clear());
  clients.length = 0;
  vi.restoreAllMocks();
});
it.each(["malformed", "missing", "denied"])(
  "offers a way back to the readiness overview for a %s course instead of retrying",
  async (kind) => {
    if (kind === "missing") data = [];
    if (kind === "denied")
      state.rpc.mockImplementation(() => response(null, { code: "42501" }));
    mount(kind === "malformed" ? "/readiness/not-a-course" : undefined);

    expect(
      await screen.findByText(
        "Die Vorbereitung für diesen Kurs ist nicht verfügbar.",
      ),
    ).toBeVisible();
    expect(
      screen.getByRole("link", { name: "Alle Vorbereitungen" }),
    ).toHaveAttribute("href", "/readiness");
    expect(
      screen.queryByRole("button", { name: /erneut|aktualisieren/i }),
    ).toBeNull();
    expect(state.rpc).toHaveBeenCalledTimes(kind === "malformed" ? 0 : 1);
  },
);

it("accepts a copied course UUID with uppercase hexadecimal characters", async () => {
  mount(`/readiness/${run.toUpperCase()}`);
  expect(
    await screen.findByRole("heading", { name: data[0].title }),
  ).toBeVisible();
  expect(state.rpc).toHaveBeenCalledWith("course_readiness", {
    p_course_run_id: run,
  });
});

it("renders derived requirements as literal authored text and excludes inapplicable failures", async () => {
  const { container } = mount();
  expect(
    await screen.findByRole("heading", { name: data[0].title }),
  ).toBeVisible();
  expect(container.querySelector("script")).toBeNull();
  expect(
    screen.getByRole("progressbar", {
      name: "Unterrichtsmaterial für 1. Januar 2039",
    }),
  ).toHaveAttribute("aria-valuenow", "0");
  expect(
    screen.getByRole("progressbar", {
      name: /^(Vorbereitungscheckliste|Preparation checklist)$/,
    }),
  ).toHaveAttribute("aria-valuenow", "75");
  expect(screen.queryByText("Nicht erforderlich", { exact: true })).toBeNull();
  expect(screen.queryByText(/Saubere Lehrmaterialien/)).toBeNull();
  expect(
    screen.getByText(data[0].settings.instructions, { exact: true }),
  ).toBeVisible();
  expect(state.rpc).toHaveBeenCalledWith("course_readiness", {
    p_course_run_id: run,
  });
  expect(screen.getByRole("link", { name: "Meeting öffnen" })).toHaveAttribute(
    "href",
    data[0].meeting_url,
  );
});
it("opens the readiness ring and switches between open and completed checks by keyboard", async () => {
  data[0].checks.push({
    code: "delivery",
    applicable: true,
    complete: true,
    blocking: false,
    responsible: "company",
    href: null,
  });
  mount("/readiness");
  const user = userEvent.setup();
  const entry = await screen.findByRole("link", {
    name: `75% 3 von 4 Schritten erledigt – ${data[0].title}`,
  });
  expect(
    within(entry).getByRole("progressbar", {
      name: /^(Vorbereitungscheckliste|Preparation checklist)$/,
    }),
  ).toHaveAttribute("aria-valuenow", "75");
  await user.click(entry);
  const checklist = within(
    await screen.findByRole("region", { name: "Vorbereitungscheckliste" }),
  );
  const open = screen.getByRole("button", { name: "Offene Punkte anzeigen" });
  open.focus();
  await user.keyboard("{Enter}");
  expect(checklist.getByRole("heading")).toHaveFocus();
  expect(checklist.getByRole("button", { name: "Offen" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  expect(checklist.getByText("Unterrichtsmaterial vorbereitet")).toBeVisible();
  expect(
    checklist.queryByText("Meeting-Link oder Unterrichtsort hinterlegt"),
  ).toBeNull();
  expect(checklist.queryByText("Nicht erforderlich")).not.toBeInTheDocument();

  const completed = screen.getByRole("button", {
    name: "Erledigte Punkte anzeigen",
  });
  completed.focus();
  await user.keyboard(" ");
  expect(checklist.getByRole("button", { name: "Erledigt" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  expect(checklist.getByRole("listitem")).toHaveTextContent("Erfüllt");
  expect(
    checklist.queryByText("Unterrichtsmaterial vorbereitet"),
  ).not.toBeInTheDocument();

  await user.click(checklist.getByRole("button", { name: "Alle" }));
  expect(checklist.getAllByRole("listitem")).toHaveLength(3);
  expect(checklist.queryByText("Nicht erforderlich")).toBeNull();
  expect(checklist.getByText("Verantwortlich: Unternehmen")).toBeVisible();
  expect(
    screen.getByRole("progressbar", {
      name: /^(Vorbereitungscheckliste|Preparation checklist)$/,
    }),
  ).toHaveAttribute("aria-valuenow", "75");
  expect(
    state.rpc.mock.calls.every(
      ([name]) =>
        name === "session_directory" ||
        name === "course_readiness" ||
        name === "course_readiness_overview" ||
        name === "course_start_planning" ||
        name === "course_workspace_entitlement",
    ),
  ).toBe(true);
});

it("returns to the chosen LMS readiness tab and the same visible progress link", async () => {
  mount("/lms?view=readiness");
  const user = userEvent.setup();
  const name = `75% 3 von 4 Schritten erledigt – ${data[0].title}`;
  await user.click(await screen.findByRole("link", { name }));
  const overview = await screen.findByRole("link", {
    name: "Alle Vorbereitungen",
  });
  expect(overview).toHaveAttribute("href", "/lms?view=readiness");
  await user.click(overview);
  const opener = await screen.findByRole("link", { name });
  await waitFor(() => expect(opener).toHaveFocus());
});

it("waits for the readiness cards before restoring focus on a cold return", async () => {
  const normal = state.rpc.getMockImplementation()!;
  let release!: () => void;
  const gate = new Promise<void>((resolve) => {
    release = resolve;
  });
  state.rpc.mockImplementation((name, args) => {
    if (name !== "course_readiness_overview") return normal(name, args);
    return Object.assign(
      gate.then(() => normal(name, args)),
      {
        abortSignal() {
          return this;
        },
      },
    );
  });
  mount({
    pathname: "/readiness",
    state: {
      readinessReturnFocus: { actor: teacher, course: run, entry: "progress" },
    },
  });
  await act(
    () =>
      new Promise<void>((done) => window.requestAnimationFrame(() => done())),
  );
  expect(document.body).toHaveFocus();
  release();
  const opener = await screen.findByRole("link", {
    name: `75% 3 von 4 Schritten erledigt – ${data[0].title}`,
  });
  await waitFor(() => expect(opener).toHaveFocus());
});

it.each([false, undefined])(
  "returns stale LMS entry history to core readiness while availability is %s",
  async (available) => {
    state.internalLms = available;
    const user = userEvent.setup();
    mount({
      pathname: `/readiness/${run}`,
      state: {
        readinessOrigin: {
          actor: teacher,
          course: run,
          lms: true,
          entry: "progress",
        },
      },
    });
    const overview = await screen.findByRole("link", {
      name: "Alle Vorbereitungen",
    });
    expect(overview).toHaveAttribute("href", "/readiness");
    await user.click(overview);
    const opener = await screen.findByRole("link", {
      name: `75% 3 von 4 Schritten erledigt – ${data[0].title}`,
    });
    await waitFor(() => expect(opener).toHaveFocus());
  },
);

it("selects checklist filters by rotation without treating the drag as another click", async () => {
  mount();
  const control = await screen.findByRole("button", {
    name: "Offene Punkte anzeigen",
  });
  const ring = screen.getByRole("progressbar", {
    name: /^(Vorbereitungscheckliste|Preparation checklist)$/,
  }).parentElement!;
  vi.spyOn(ring, "getBoundingClientRect").mockReturnValue(
    new DOMRect(0, 0, 112, 112),
  );
  const capture = vi.fn();
  Object.assign(control, { setPointerCapture: capture });
  const pointer = { pointerId: 1, isPrimary: true, button: 0 };
  const top = { ...pointer, clientX: 56, clientY: 12 };
  const right = { ...pointer, clientX: 100, clientY: 56 };
  const left = { ...pointer, clientX: 12, clientY: 56 };

  fireEvent.pointerDown(control, top);
  fireEvent.pointerMove(control, right);
  fireEvent.pointerUp(control, right);
  fireEvent.click(control, { detail: 1 });
  expect(capture).toHaveBeenCalledWith(1);
  expect(screen.getByRole("button", { name: "Erledigt" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );

  fireEvent.pointerDown(control, top);
  fireEvent.pointerMove(control, left);
  fireEvent.pointerUp(control, left);
  fireEvent.click(control, { detail: 1 });
  expect(screen.getByRole("button", { name: "Offen" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  expect(
    screen.getByRole("progressbar", {
      name: /^(Vorbereitungscheckliste|Preparation checklist)$/,
    }),
  ).toHaveAttribute("aria-valuenow", "75");

  const center = { ...pointer, clientX: 56, clientY: 56 };
  fireEvent.pointerDown(control, top);
  fireEvent.pointerMove(control, center);
  fireEvent.pointerUp(control, center);
  fireEvent.click(control, { detail: 1 });
  expect(screen.getByRole("button", { name: "Offen" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );

  fireEvent.pointerDown(control, top);
  fireEvent.pointerCancel(control, pointer);
  fireEvent.pointerUp(control, right);
  expect(screen.getByRole("button", { name: "Offen" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
});

it("explains an empty checklist filter in English", async () => {
  await i18n.changeLanguage("en");
  mount();
  const checklist = within(
    await screen.findByRole("region", { name: "Preparation checklist" }),
  );
  await userEvent.click(checklist.getByRole("button", { name: "Completed" }));
  expect(checklist.getByRole("status")).toHaveTextContent(
    "No requirements completed yet.",
  );
  expect(checklist.queryByRole("listitem")).not.toBeInTheDocument();
});

it("keeps one material link and confirms only the selected teaching date after a receipt", async () => {
  const [first] = data[0].prepared_days!;
  data[0].prepared_days!.push({
    ...first,
    day: "2039-01-02",
    schedule_key: "b".repeat(32),
  });
  mount();
  const user = userEvent.setup();
  const [action, second] = await screen.findAllByRole("checkbox", {
    name: /Material ist bereit –/,
  });
  const materials = await screen.findAllByRole("link", {
    name: "Materialien öffnen",
  });
  expect(materials).toHaveLength(1);
  expect(materials[0]).toHaveAttribute(
    "href",
    `/courses/${run}/workspace#course-materials`,
  );
  let confirm!: (value: { data: string; error: null }) => void;
  const pending = new Promise<{ data: string; error: null }>((resolve) => {
    confirm = resolve;
  });
  state.rpc.mockImplementation((name) => {
    if (name === "session_directory") return response([...state.roles]);
    if (name === "mark_course_day_prepared") return pending;
    if (name === "course_workspace_entitlement")
      return response({ lms_enabled: true });
    return response(structuredClone(data));
  });
  await user.click(action);
  expect(await screen.findByText("Wird gespeichert …")).toBeVisible();
  expect(action).not.toBeChecked();
  expect(action).toBeDisabled();
  await act(async () => {
    first.prepared = true;
    confirm({ data: first.day, error: null });
  });
  await waitFor(() => expect(action).toBeChecked());
  expect(second).not.toBeChecked();
  expect(
    state.rpc.mock.calls.filter(
      ([name]) => name === "mark_course_day_prepared",
    ),
  ).toEqual([
    [
      "mark_course_day_prepared",
      {
        p_run_id: run,
        p_day: "2039-01-01",
        p_schedule_key: "a".repeat(32),
      },
    ],
  ]);
});
it("keeps the teaching checklist while LMS links and empty versioned notes are hidden", async () => {
  state.internalLms = false;
  data[0].settings.instructions = " ";
  data[0].exam_decision = {
    state: "undecided",
    version: 1,
    can_confirm_none: true,
  };
  data[0].checks.push({
    code: "exam",
    applicable: true,
    complete: false,
    blocking: false,
    responsible: "lecturer",
    href: null,
  });
  mount();
  expect(
    await screen.findByRole("checkbox", { name: /Material ist bereit/ }),
  ).toBeVisible();
  expect(
    screen.getByRole("button", { name: "Ohne Klausur bestätigen" }),
  ).toBeVisible();
  expect(screen.queryByRole("link", { name: "Materialien öffnen" })).toBeNull();
  expect(
    screen.queryByRole("heading", { name: /Hinweise, Version/ }),
  ).toBeNull();
  expect(
    state.rpc.mock.calls.some(
      ([name]) => name === "course_workspace_entitlement",
    ),
  ).toBe(false);
  expect(
    state.rpc.mock.calls.some(
      ([name]) => name === "course_workspace_navigation",
    ),
  ).toBe(false);
});
it.each([true, false])(
  "keeps no-exam confirmation available with Premium set to %s",
  async (premium) => {
    data[0].exam_decision = {
      version: 3,
      state: "undecided",
      can_confirm_none: true,
    };
    data[0].checks.push({
      code: "exam",
      applicable: true,
      complete: false,
      blocking: true,
      responsible: "lecturer",
      href: null,
    });
    const user = userEvent.setup();
    state.rpc.mockImplementation((name) => {
      if (name === "session_directory") return response([...state.roles]);
      if (name === "course_workspace_navigation")
        return examNavigation(premium);
      if (name === "confirm_course_without_exam") {
        data[0].exam_decision = {
          version: 4,
          state: "none",
          can_confirm_none: false,
        };
        data[0].checks.at(-1)!.complete = true;
        data[0].completed_count = 4;
        data[0].percentage = 100;
        return response(4);
      }
      return response(
        name === "course_readiness" ? structuredClone(data) : run,
      );
    });
    mount();
    const openExam = { name: "Klausur öffnen" };
    if (premium) {
      expect(await screen.findByRole("link", openExam)).toHaveAttribute(
        "href",
        `/courses/${run}/workspace#course-exam`,
      );
    } else {
      expect(
        await screen.findByText(
          "Klausuren lassen sich für diesen Kurs mit Premium-LMS einrichten.",
        ),
      ).toBeVisible();
      expect(screen.queryByRole("link", openExam)).not.toBeInTheDocument();
    }
    expect(state.rpc).toHaveBeenCalledWith("course_workspace_navigation", {
      p_run_id: run,
    });
    await user.click(
      screen.getByRole("button", { name: "Ohne Klausur bestätigen" }),
    );
    expect(await screen.findByText("Keine Klausur vorgesehen")).toBeVisible();
    expect(state.rpc).toHaveBeenCalledWith("confirm_course_without_exam", {
      p_run_id: run,
      p_expected_version: 3,
    });
    expect(
      screen.getByRole("progressbar", { name: "Vorbereitungscheckliste" }),
    ).toHaveAttribute("aria-valuenow", "100");
    expect(
      screen.queryByRole("button", { name: "Ohne Klausur bestätigen" }),
    ).toBeNull();
  },
);

it.each([true, false])(
  "retains a required exam with Premium set to %s",
  async (premium) => {
    data[0].exam_decision = {
      version: 1,
      state: "required",
      can_confirm_none: false,
    };
    data[0].checks.push({
      code: "exam",
      applicable: true,
      complete: false,
      blocking: true,
      responsible: "lecturer",
      href: null,
    });
    state.rpc.mockImplementation((name) =>
      name === "session_directory"
        ? response([...state.roles])
        : name === "course_workspace_navigation"
          ? examNavigation(premium, true)
          : response(structuredClone(data)),
    );
    mount();
    expect(
      await screen.findByText("Für diesen Kurs ist eine Klausur vereinbart."),
    ).toBeVisible();
    if (premium) {
      expect(
        await screen.findByRole("link", { name: "Klausur öffnen" }),
      ).toBeVisible();
    } else {
      expect(
        await screen.findByText(
          "Klausuren lassen sich für diesen Kurs mit Premium-LMS einrichten.",
        ),
      ).toBeVisible();
      expect(screen.queryByRole("link", { name: "Klausur öffnen" })).toBeNull();
    }
    expect(
      screen.queryByRole("button", { name: "Ohne Klausur bestätigen" }),
    ).toBeNull();
  },
);

it("filters a manager's catalogue down to their own teaching assignments", async () => {
  data.push({
    ...course(),
    id: task,
    title: "Another lecturer's assignment",
    lecturers: [],
  });
  mount("/readiness?own=1");
  expect(
    await screen.findByRole("link", { name: data[0].title }),
  ).toBeVisible();
  expect(screen.queryByRole("link", { name: data[1].title })).toBeNull();
  const link = screen.getByRole("link", { name: data[0].title });
  expect(link).toHaveAttribute("href", `/readiness/${run}?own=1`);
});
it("shows only the lecturer's access checkbox and ignores retired exam requirements", async () => {
  data[0].checks.push(
    {
      code: "exam",
      applicable: true,
      complete: false,
      blocking: false,
      responsible: "lecturer",
      href: null,
    },
    {
      code: "access",
      applicable: true,
      complete: false,
      blocking: false,
      responsible: "lecturer",
      href: null,
    },
  );
  data[0].access_checks = [
    {
      id: teacher,
      display_name: "Fictional teacher",
      access_key: "b".repeat(32),
      prepared: false,
    },
    {
      id: run,
      display_name: "Fictional colleague",
      access_key: "c".repeat(32),
      prepared: false,
    },
  ];
  mount();
  const checklist = within(
    await screen.findByRole("region", { name: "Vorbereitungscheckliste" }),
  );
  expect(checklist.queryByText("Klausur vorbereitet")).not.toBeInTheDocument();
  expect(
    checklist.getAllByRole("checkbox", { name: "Zugang geprüft" }),
  ).toHaveLength(1);
  state.rpc.mockImplementation((name) => {
    if (name === "session_directory") return response([...state.roles]);
    if (name === "set_course_access_prepared") {
      data[0].access_checks![0].prepared = true;
      return response(run);
    }
    return response(structuredClone(data));
  });
  const control = checklist.getByRole("checkbox", { name: "Zugang geprüft" });
  await userEvent.click(control);
  expect(state.rpc).toHaveBeenCalledWith("set_course_access_prepared", {
    p_run_id: run,
    p_access_key: "b".repeat(32),
    p_prepared: true,
  });
  await waitFor(() => expect(control).toBeChecked());
});

it("does not render readiness returned for a different course", async () => {
  const anotherRun = "e8000000-0000-4000-8000-000000000020";
  mount(`/readiness/${anotherRun}`);
  expect(await screen.findByRole("alert")).toBeVisible();
  expect(screen.queryByText(data[0].title)).not.toBeInTheDocument();
  expect(
    screen.queryByText(data[0].settings.instructions),
  ).not.toBeInTheDocument();
});

it("records the current instruction version and replaces the acknowledgement action with its receipt", async () => {
  mount();
  const user = userEvent.setup();
  const acknowledge = await screen.findByRole("button", {
    name: "Diese Version gelesen und verstanden",
  });
  state.rpc.mockImplementation((name) => {
    if (name === "session_directory") return response([...state.roles]);
    if (name === "acknowledge_course_instructions") {
      data[0].lecturers[0].acknowledged = true;
      return response("e8000000-0000-4000-8000-000000000012");
    }
    return response(structuredClone(data));
  });
  await user.click(acknowledge);
  expect(await screen.findByText("Bestätigt", { exact: true })).toBeVisible();
  expect(
    screen.queryByRole("button", {
      name: "Diese Version gelesen und verstanden",
    }),
  ).not.toBeInTheDocument();
  expect(state.rpc).toHaveBeenCalledWith("acknowledge_course_instructions", {
    p_course_run_id: run,
    p_instruction_version: 4,
    p_request_id: expect.any(String),
  });
});
it("a denied refresh removes retained private preparation instead of showing stale records", async () => {
  mount();
  await screen.findByText(data[0].settings.instructions, { exact: true });
  state.rpc.mockReturnValue(
    response(null, { code: "42501", message: "Access revoked" }),
  );
  await userEvent.click(screen.getByRole("button", { name: "Aktualisieren" }));
  await waitFor(() =>
    expect(
      screen.queryByText(data[0].settings.instructions, { exact: true }),
    ).not.toBeInTheDocument(),
  );
  expect(screen.getByRole("alert")).toBeVisible();
});
it("keeps an edited settings draft through language switching and converts its named time zone", async () => {
  mount();
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Konfiguration bearbeiten" }),
  );
  expect(screen.getByRole("dialog")).toHaveAttribute("data-wide", "true");
  await user.clear(screen.getByRole("textbox", { name: "Kurshinweise" }));
  await user.type(
    screen.getByRole("textbox", { name: "Kurshinweise" }),
    "Fictional new authored instructions",
  );
  await user.type(
    screen.getByLabelText("Vorbereitungsfrist", { exact: true }),
    "2039-01-01T09:00",
  );
  await act(() => i18n.changeLanguage("en"));
  expect(
    screen.getByRole("textbox", { name: "Course instructions" }),
  ).toHaveValue("Fictional new authored instructions");
  await user.click(screen.getByRole("button", { name: "Save online" }));
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith(
      "save_readiness_settings",
      expect.objectContaining({
        p_course_run_id: run,
        p_expected_version: 3,
        p_payload: expect.objectContaining({
          instructions: "Fictional new authored instructions",
          preparation_deadline: "2039-01-01T08:00:00.000Z",
        }),
      }),
    ),
  );
});
it("reuses the task creation request on an uncertain response instead of duplicating a task", async () => {
  mount();
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Aufgabe hinzufügen" }),
  );
  await user.type(
    screen.getByLabelText("Aufgabe", { exact: true }),
    "Fictional scoped task",
  );
  state.rpc.mockImplementation((name) =>
    name === "session_directory"
      ? response([...state.roles])
      : name === "save_readiness_task"
        ? response(null, { message: "Uncertain network response" })
        : response(structuredClone(data)),
  );
  await user.click(screen.getByRole("button", { name: "Online speichern" }));
  await screen.findByText(/Die Änderung wurde nicht bestätigt/);
  await user.click(screen.getByRole("button", { name: "Online speichern" }));
  await waitFor(() =>
    expect(
      state.rpc.mock.calls.filter(([name]) => name === "save_readiness_task"),
    ).toHaveLength(2),
  );
  const writes = state.rpc.mock.calls.filter(
    ([name]) => name === "save_readiness_task",
  );
  expect(writes[0][1].p_request_id).toBe(writes[1][1].p_request_id);
  expect(writes[0][1].p_payload).toEqual({
    title: "Fictional scoped task",
    responsible_user_id: teacher,
    required: true,
    due_at: null,
    archived: false,
  });
});
it.each(["PT409", "40001"])(
  "keeps prior completion state after a versioned task returns %s",
  async (code) => {
    data[0].tasks = [
      {
        id: task,
        title: "Fictional assigned task",
        required: true,
        responsible_user_id: teacher,
        responsible_name: "Fictional teacher",
        due_at: null,
        completed_at: null,
        version: 8,
        can_complete: true,
      },
    ];
    mount();
    state.rpc.mockImplementation((name) =>
      name === "session_directory"
        ? response([...state.roles])
        : name === "complete_readiness_task"
          ? response(null, { code, message: "stale" })
          : response(structuredClone(data)),
    );
    await userEvent.click(
      await screen.findByRole("button", {
        name: "Als erledigt bestätigen",
      }),
    );
    await screen.findByText(/Die Daten wurden zwischenzeitlich geändert/);
    expect(state.rpc).toHaveBeenCalledWith("complete_readiness_task", {
      p_task_id: task,
      p_completed: true,
      p_expected_version: 8,
      p_request_id: expect.any(String),
    });
    expect(
      screen.queryByRole("button", { name: "Erledigung zurücknehmen" }),
    ).not.toBeInTheDocument();
  },
);
it("does not expose management controls to an assigned lecturer and disables online actions offline", async () => {
  data[0].can_manage = false;
  state.online = false;
  mount();
  await screen.findByRole("heading", { name: data[0].title });
  expect(
    screen.queryByRole("button", { name: "Konfiguration bearbeiten" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "Aufgabe hinzufügen" }),
  ).not.toBeInTheDocument();
  expect(
    screen.getByRole("checkbox", {
      name: /Material ist bereit –/,
    }),
  ).toBeDisabled();
  expect(screen.getByRole("button", { name: "Aktualisieren" })).toBeDisabled();
  expect(screen.getByText(/Du bist offline/)).toBeVisible();
});
it("filters the overview and offers honest empty and no-match states in both languages", async () => {
  mount("/readiness");
  await screen.findByRole("link", { name: data[0].title });
  await userEvent.click(screen.getByText("Filter", { exact: true }));
  await userEvent.selectOptions(
    screen.getByLabelText("Status filtern"),
    "ready",
  );
  expect(
    screen.getByText("Keine Kurse entsprechen diesen Filtern."),
  ).toBeVisible();
  await act(() => i18n.changeLanguage("en"));
  expect(screen.getByLabelText("Filter by status")).toHaveValue("ready");
  expect(screen.getByText("No courses match these filters.")).toBeVisible();
});
it("keeps readiness filters when returning from a course and can clear them", async () => {
  mount("/readiness?status=attention_required&past=1");
  const user = userEvent.setup();
  await user.click(await screen.findByText("Filter", { exact: true }));
  await user.type(
    await screen.findByLabelText("Kurs oder Organisation suchen"),
    "Fictional",
  );
  const courseLink = await screen.findByRole("link", { name: data[0].title });
  expect(courseLink).toHaveAttribute(
    "href",
    `/readiness/${run}?status=attention_required&past=1`,
  );
  await user.click(courseLink);
  await screen.findByRole("heading", { name: data[0].title });
  await user.click(screen.getByRole("link", { name: "Alle Vorbereitungen" }));
  await user.click(await screen.findByText("Filter", { exact: true }));
  const search = await screen.findByLabelText("Kurs oder Organisation suchen");
  expect(search).toHaveValue("Fictional");
  expect(screen.getByLabelText("Status filtern")).toHaveValue(
    "attention_required",
  );
  await user.click(screen.getByRole("button", { name: "Filter zurücksetzen" }));
  expect(search).toHaveValue("");
  expect(screen.getByLabelText("Status filtern")).toHaveValue("");
});

it("rejects invalid destinations and unsafe meeting links returned by malformed API data", async () => {
  data[0].meeting_url = "javascript:alert(1)";
  mount();
  await screen.findByRole("heading", { name: data[0].title });
  expect(
    screen.queryByRole("link", { name: "Meeting öffnen" }),
  ).not.toBeInTheDocument();
  data[0].checks[0].href = "//evil.example.invalid";
  await userEvent.click(screen.getByRole("button", { name: "Aktualisieren" }));
  await waitFor(() =>
    expect(
      screen.queryByRole("heading", { name: data[0].title }),
    ).not.toBeInTheDocument(),
  );
});
it("keeps the exact preparation deadline when editing instructions during a repeated Berlin hour", async () => {
  const saved = "2026-10-25T01:30:59.123456Z";
  data[0].settings.preparation_deadline = saved;
  mount();
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Konfiguration bearbeiten" }),
  );
  expect(
    screen.getByLabelText("Vorbereitungsfrist", { exact: true }),
  ).toHaveValue("2026-10-25T02:30");
  const field = screen.getByRole("textbox", { name: "Kurshinweise" });
  await user.clear(field);
  await user.type(field, "Fictional updated instructions");
  await user.click(screen.getByRole("button", { name: "Online speichern" }));
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith(
      "save_readiness_settings",
      expect.objectContaining({
        p_payload: expect.objectContaining({
          instructions: "Fictional updated instructions",
          preparation_deadline: saved,
        }),
      }),
    ),
  );
});

it("keeps the exact task due instant when only the title changes", async () => {
  const saved = "2026-10-25T00:30:55.123456Z";
  data[0].tasks = [
    {
      id: task,
      title: "Fictional task",
      responsible_user_id: teacher,
      responsible_name: "Fictional teacher",
      required: true,
      due_at: saved,
      completed_at: null,
      version: 2,
      can_complete: true,
    },
  ];
  mount();
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Aufgabe bearbeiten" }),
  );
  const field = screen.getByLabelText("Aufgabe", { exact: true });
  await user.clear(field);
  await user.type(field, "Renamed fictional task");
  await user.click(screen.getByRole("button", { name: "Online speichern" }));
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith(
      "save_readiness_task",
      expect.objectContaining({
        p_payload: expect.objectContaining({
          title: "Renamed fictional task",
          due_at: saved,
        }),
      }),
    ),
  );
});
