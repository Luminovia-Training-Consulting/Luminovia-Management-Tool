/** Regression coverage for the own-course dashboard, phases and protected cache. */
import {
  onlineManager,
  QueryClient,
  QueryClientProvider,
} from "@tanstack/react-query";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import type { CourseOverview } from "./api";
import { LearningHubPage } from "./course-hub";
import * as phases from "./course-phase";
import type { MaterialMetadata } from "./material-metadata-schema";

const upcomingId = "44615db0-b02d-4774-94ae-03de3d5ab165";
const previousId = "44615db0-b02d-4774-94ae-03de3d5ab166";

const testSession = {
  user: { id: "fictional-learner" },
  access_token: `fixture.${btoa(JSON.stringify({ session_id: "fixture-session", aal: "aal1" }))}.token`,
};

const fixture = vi.hoisted(() => ({
  courses: [] as CourseOverview[],
  invitations: [] as {
    organisation_id: string;
    organisation_name: string;
    version: number;
  }[],
  capabilityReads: 0,
  capabilityRead: undefined as Promise<boolean> | undefined,
  courseReads: 0,
  courseRead: undefined as Promise<void> | undefined,
  courseOptionsRead: undefined as Promise<void> | undefined,
  courseOptionsCalls: [] as (string | null)[],
  nextCourseOption: false,
  courseOptionsForbidden: false,
  materials: [] as {
    id: string;
    course_id: string;
    course_title: string;
    name: string;
    category: string;
    version: number;
    can_upload: boolean;
    can_edit_metadata?: boolean;
    metadata_revision?: number;
    metadata?: MaterialMetadata;
  }[],
  revise: vi.fn(),
  nextPageForbidden: false,
  roles: ["participant"] as string[],
  calls: [] as {
    p_course_id?: string;
    p_search?: string;
    p_category?: string;
    p_offset?: number;
    p_after_id?: string | null;
  }[],
}));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: testSession }),
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    auth: {
      getSession: async () => ({ data: { session: testSession }, error: null }),
    },
    rpc: (name: string, args: (typeof fixture.calls)[number] = {}) =>
      name === "set_course_material_metadata"
        ? fixture.revise(args)
        : name === "published_course_exam_results"
          ? Promise.resolve({
              data: { average: null, results: [] },
              error: null,
            })
          : {
              abortSignal: () => {
                const response = (async () => {
                  if (name === "installation_capabilities") {
                    fixture.capabilityReads++;
                    return {
                      data: {
                        edition: "internal",
                        lms_available: (await fixture.capabilityRead) ?? true,
                      },
                      error: null,
                    };
                  }
                  if (
                    name === "my_course_workspaces" &&
                    args.p_after_id !== undefined
                  ) {
                    fixture.courseOptionsCalls.push(args.p_after_id);
                    await fixture.courseOptionsRead;
                    if (fixture.courseOptionsForbidden)
                      return { error: { code: "42501" }, status: 403 };
                    return {
                      data: {
                        items: [
                          {
                            id: args.p_after_id ? previousId : upcomingId,
                            title: args.p_after_id
                              ? "Older course"
                              : "Upcoming course",
                            time_zone: "Europe/Berlin",
                            lms_enabled: true,
                            starts_at: null,
                            ends_at: null,
                            organisation_name: null,
                            instructor_names: [],
                            session_count: 0,
                            elapsed_session_count: 0,
                          },
                        ],
                        next_cursor:
                          fixture.nextCourseOption && !args.p_after_id
                            ? { id: upcomingId, at: null }
                            : null,
                      },
                      error: null,
                    };
                  }
                  if (name === "my_course_workspaces") fixture.courseReads++;
                  await fixture.courseRead;
                  if (name === "search_course_materials") {
                    fixture.calls.push(args);
                    const offset = args.p_offset ?? 0;
                    if (offset && fixture.nextPageForbidden)
                      return {
                        data: null,
                        error: { code: "42501" },
                        status: 403,
                      };
                    const matches = fixture.materials.filter(
                      (file) =>
                        (!args.p_course_id ||
                          args.p_course_id === file.course_id) &&
                        (args.p_category === "archived"
                          ? file.metadata?.library_archived === true
                          : !file.metadata?.library_archived &&
                            (args.p_category === "master"
                              ? file.metadata?.library_master === true
                              : !args.p_category ||
                                args.p_category === file.category)) &&
                        file.name
                          .toLowerCase()
                          .includes((args.p_search ?? "").toLowerCase()),
                    );
                    return {
                      data: matches.slice(offset, offset + 25),
                      error: null,
                    };
                  }
                  return {
                    data:
                      name === "my_course_workspaces"
                        ? fixture.courses
                        : fixture.invitations,
                    error: null,
                  };
                })();
                return Object.assign(response, { setHeader: () => response });
              },
            },
    from: () => ({
      select: () => ({
        eq: async () => ({
          data: fixture.roles.map((role) => ({ role })),
          error: null,
        }),
      }),
    }),
  }),
}));

/** Return displayed dates as real ISO instants relative to the test run. */
function date(offset: number) {
  return new Date(Date.now() + offset * 86_400_000).toISOString();
}

beforeEach(async () => {
  await i18n.changeLanguage("de");
  fixture.capabilityReads = 0;
  fixture.capabilityRead = undefined;
  fixture.courseReads = 0;
  fixture.courseRead = undefined;
  fixture.courseOptionsRead = undefined;
  fixture.courseOptionsCalls = [];
  fixture.nextCourseOption = false;
  fixture.courseOptionsForbidden = false;
  fixture.invitations = [];
  fixture.materials = [];
  fixture.calls = [];
  fixture.revise.mockReset();
  fixture.nextPageForbidden = false;
  fixture.roles = ["participant"];
  const base = {
    description: "",
    syllabus: "",
    time_zone: "Europe/Berlin",
    venue: "",
    delivery_type: "online",
    lms_enabled: true,
    participant: true,
  };
  fixture.courses = [
    {
      ...base,
      id: "later",
      title: "Fictional workshop",
      organisation_name: "Fictional company B",
      starts_at: date(10),
      ends_at: date(11),
    },
    {
      ...base,
      id: "soon",
      title: "Upcoming course",
      starts_at: date(2),
      ends_at: date(3),
    },
    {
      ...base,
      id: "now",
      title: "Current course",
      organisation_name: "Fictional company A",
      starts_at: date(-1),
      ends_at: date(1),
      next_start_at: date(1),
    },
    {
      ...base,
      id: "finished",
      title: "Completed course",
      starts_at: date(-4),
      ends_at: date(-3),
      lms_enabled: false,
    },
  ];
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  onlineManager.setOnline(true);
});

it("waits for the installation before reading the catalogue on a cold LMS visit", async () => {
  let complete!: (available: boolean) => void;
  fixture.capabilityRead = new Promise((resolve) => {
    complete = resolve;
  });
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: 0 } },
  });
  render(
    <QueryClientProvider client={queryClient}>
      <MemoryRouter>
        <LearningHubPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  expect(screen.getByRole("status")).toBeVisible();
  expect(fixture.capabilityReads).toBe(1);
  expect(fixture.courseReads).toBe(0);
  await act(async () => complete(false));
  expect(
    await screen.findByRole("heading", { name: i18n.t("notFound") }),
  ).toBeVisible();
  expect(fixture.courseReads).toBe(0);
});

it("groups current, next and past courses and preserves a direct scoped chat destination", async () => {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: 0 } },
  });
  render(
    <QueryClientProvider client={queryClient}>
      <MemoryRouter>
        <LearningHubPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  const current = await screen.findByRole("region", { name: "Laufende Kurse" });
  expect(
    screen.getByRole("link", { name: "Hilfe & Anleitungen" }),
  ).toHaveAttribute("href", "/help?topic=lms-learning");
  expect(within(current).getByText("Fictional company A")).toBeVisible();
  // Phase colors stay paired with text, independently of access to course chat.
  expect(within(current).getByRole("article")).toHaveAttribute(
    "data-tone",
    "mint",
  );
  expect(within(current).getByText("Läuft", { exact: true })).toBeVisible();
  expect(
    within(current).getByRole("link", { name: "Kurs-Chat" }),
  ).toHaveAttribute("href", "/courses/now/workspace#course-chat");
  const upcoming = screen.getByRole("region", { name: "Kommende Kurse" });
  expect(
    within(upcoming)
      .getAllByRole("heading")
      .map((item) => item.textContent),
  ).toEqual(["Kommende Kurse", "Upcoming course", "Fictional workshop"]);
  const completed = screen.getByRole("region", {
    name: "Vergangene Kurse",
  });
  expect(within(completed).getByText("Standard-LMS")).toBeVisible();
  expect(within(completed).getByRole("article")).toHaveAttribute(
    "data-tone",
    "violet",
  );
  expect(within(completed).getByText("Termine vergangen")).toBeVisible();
  expect(
    within(completed).getByRole("link", { name: "Kurs öffnen" }),
  ).toHaveAttribute("href", "/courses/finished/workspace");
  expect(
    within(completed).queryByRole("link", { name: "Kurs-Chat" }),
  ).toBeNull();

  const phases = screen.getByRole("combobox", {
    name: "Kurse nach Zeitraum filtern",
  });
  fireEvent.change(phases, { target: { value: "completed" } });
  expect(
    screen.getByRole("region", { name: "Vergangene Kurse" }),
  ).toBeVisible();
  expect(screen.queryByRole("region", { name: "Laufende Kurse" })).toBeNull();
  fireEvent.change(phases, { target: { value: "unscheduled" } });
  expect(screen.getByText("Keine Kurse in diesem Zeitraum.")).toBeVisible();
  fireEvent.change(phases, { target: { value: "all" } });

  vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
  fireEvent(window, new Event("offline"));
  expect(await screen.findByText(/Verbinde dich|Offline/)).toBeVisible();
  expect(screen.queryByText("Fictional company A")).toBeNull();
});

it("loads results without polling the course list, then fetches courses when opening their dashboard", async () => {
  await import("./timed-exam");
  vi.useFakeTimers();
  try {
    const client = new QueryClient();
    render(
      <QueryClientProvider client={client}>
        <MemoryRouter initialEntries={["/learning?view=results"]}>
          <LearningHubPage />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    await act(async () => {
      await vi.advanceTimersByTimeAsync(30_050);
    });
    expect(
      screen.getByRole("heading", { name: "Klausurergebnisse" }),
    ).toBeVisible();
    expect(fixture.courseReads).toBe(0);

    fireEvent.click(screen.getByRole("link", { name: "Kursübersicht" }));
    await act(async () => {
      await vi.advanceTimersByTimeAsync(50);
    });
    expect(screen.getByRole("link", { name: "Current course" })).toBeVisible();
    expect(fixture.courseReads).toBe(1);

    fireEvent.click(screen.getByRole("link", { name: "Klausurergebnisse" }));
    await act(async () => {
      await vi.advanceTimersByTimeAsync(20_050);
    });
    expect(
      screen.getByRole("heading", { name: "Klausurergebnisse" }),
    ).toBeVisible();
    expect(fixture.courseReads).toBe(1);
  } finally {
    cleanup();
    vi.useRealTimers();
  }
});

it("moves a course between the learner's phase groups before the next server read", async () => {
  vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
  try {
    const initial = Date.now();
    const course = {
      ...fixture.courses[0],
      starts_at: new Date(initial + 1_000).toISOString(),
      ends_at: new Date(initial + 2_000).toISOString(),
    };
    fixture.courses = [course];
    render(
      <QueryClientProvider client={new QueryClient()}>
        <MemoryRouter>
          <LearningHubPage />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    await act(() => vi.advanceTimersByTimeAsync(100));
    expect(
      within(screen.getByRole("region", { name: "Kommende Kurse" })).getByText(
        course.title,
      ),
    ).toBeVisible();
    await act(() => vi.advanceTimersByTimeAsync(900));
    expect(
      within(screen.getByRole("region", { name: "Laufende Kurse" })).getByText(
        course.title,
      ),
    ).toBeVisible();
    await act(() => vi.advanceTimersByTimeAsync(1_000));
    expect(
      within(
        screen.getByRole("region", { name: "Vergangene Kurse" }),
      ).getByText(course.title),
    ).toBeVisible();
    expect(fixture.courseReads).toBe(1);
  } finally {
    vi.useRealTimers();
  }
});

it("reuses one classification per course when changing the displayed phase", async () => {
  const classify = vi.spyOn(phases, "coursePhaseWindow");
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MemoryRouter>
        <LearningHubPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  await screen.findByRole("link", { name: "Current course" });
  expect(classify).toHaveBeenCalledTimes(fixture.courses.length);
  classify.mockClear();

  fireEvent.change(
    screen.getByRole("combobox", { name: "Kurse nach Zeitraum filtern" }),
    {
      target: { value: "upcoming" },
    },
  );

  expect(screen.getByRole("link", { name: "Upcoming course" })).toBeVisible();
  expect(
    screen.queryByRole("link", { name: "Current course" }),
  ).not.toBeInTheDocument();
  expect(classify).not.toHaveBeenCalled();
});

it("waits for current company courses and invitations after reconnecting with a warm cache", async () => {
  fixture.invitations = [
    {
      organisation_id: "invitation-company",
      organisation_name: "Fictional invitation",
      version: 1,
    },
  ];
  const connectivity = vi
    .spyOn(navigator, "onLine", "get")
    .mockReturnValue(true);
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={queryClient}>
      <MemoryRouter>
        <LearningHubPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Fictional company A")).toBeVisible();
  expect(
    await screen.findByRole("button", { name: /Fictional invitation/ }),
  ).toBeVisible();
  connectivity.mockReturnValue(false);
  fireEvent(window, new Event("offline"));
  expect(screen.queryByText("Fictional company A")).toBeNull();

  let completeRead!: () => void;
  fixture.courseRead = new Promise((resolve) => {
    completeRead = resolve;
  });
  fixture.courses = fixture.courses.filter((course) => course.id !== "now");
  fixture.invitations = [];
  connectivity.mockReturnValue(true);
  fireEvent(window, new Event("online"));
  expect(screen.queryByText("Fictional company A")).toBeNull();
  expect(screen.queryByText("Fictional company B")).toBeNull();
  expect(
    screen.queryByRole("button", { name: /Fictional invitation/ }),
  ).toBeNull();
  await act(async () => completeRead());
  expect(await screen.findByText("Fictional company B")).toBeVisible();
  expect(screen.queryByText("Fictional company A")).toBeNull();
  expect(
    screen.queryByRole("button", { name: /Fictional invitation/ }),
  ).toBeNull();
  cleanup();
  queryClient.clear();
});

it("shows materials during a slow course list read and can select an older course", async () => {
  let complete!: () => void;
  fixture.courseOptionsRead = new Promise((resolve) => {
    complete = resolve;
  });
  fixture.nextCourseOption = true;
  fixture.materials = [
    {
      id: "fictional-material",
      course_id: previousId,
      course_title: "Older course",
      name: "Fictional material.pdf",
      category: "material",
      version: 1,
      can_upload: false,
    },
  ];
  const client = new QueryClient();
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={["/learning?view=materials"]}>
        <LearningHubPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Fictional material.pdf")).toBeVisible();
  expect(fixture.courseReads).toBe(0);
  expect(fixture.courseOptionsCalls).toEqual([null]);
  await act(async () => complete());
  fireEvent.click(
    await screen.findByRole("button", { name: "Weitere Kurse laden" }),
  );
  const courseFilter = screen.getByRole("combobox", {
    name: "Nach Kurs filtern",
  });
  expect(
    await within(courseFilter).findByRole("option", { name: "Older course" }),
  ).toBeVisible();
  fireEvent.change(courseFilter, { target: { value: previousId } });
  expect(await screen.findByText("Fictional material.pdf")).toBeVisible();
  expect(fixture.courseOptionsCalls).toEqual([null, upcomingId]);
  expect(fixture.calls.at(-1)?.p_course_id).toBe(previousId);

  fixture.courseOptionsForbidden = true;
  await act(() =>
    client.invalidateQueries({
      queryKey: ["course-workspaces", "fictional-learner", "directory"],
    }),
  );
  await waitFor(() => expect(courseFilter).toBeDisabled());
  expect(courseFilter).toHaveValue("");
  expect(
    within(courseFilter).queryByRole("option", { name: "Older course" }),
  ).toBeNull();
  expect(await screen.findByText("Fictional material.pdf")).toBeVisible();
  await waitFor(() => expect(fixture.calls.at(-1)?.p_course_id).toBeNull());
});

it("selects course material matches beyond the visible page and clears the scope on search", async () => {
  fixture.materials = Array.from({ length: 26 }, (_, index) => ({
    id: `file-${index}`,
    course_id: upcomingId,
    course_title: "Fictional materials",
    name: `Slides ${index}.pdf`,
    category: "material",
    version: 1,
    can_upload: false,
  }));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MemoryRouter initialEntries={["/learning?view=materials"]}>
        <LearningHubPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Slides 0.pdf")).toBeVisible();
  expect(screen.queryByText("Slides 25.pdf")).toBeNull();
  const selectFirst = screen.getByRole("checkbox", {
    name: "Datei auswählen: Slides 0.pdf",
  });
  fireEvent.click(selectFirst);
  expect(selectFirst).toBeChecked();
  fireEvent.click(
    screen.getByRole("checkbox", { name: "Alle Dateien auswählen" }),
  );
  expect(await screen.findByText("26 Dateien ausgewählt")).toBeVisible();
  expect(fixture.calls.some(({ p_offset }) => p_offset === 24)).toBe(true);
  expect(screen.queryByText("Slides 25.pdf")).toBeNull();
  fireEvent.change(screen.getByRole("searchbox"), {
    target: { value: "Slides 25" },
  });
  expect(await screen.findByText("Slides 25.pdf")).toBeVisible();
  expect(
    screen.getByRole("checkbox", { name: "Datei auswählen: Slides 25.pdf" }),
  ).not.toBeChecked();
});

it("gives a lecturer a direct return from course materials to the teaching catalogue", async () => {
  fixture.roles = ["lecturer"];
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MemoryRouter initialEntries={["/learning?view=materials"]}>
        <LearningHubPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  expect(
    await screen.findByRole("link", { name: "Alle Kurse" }),
  ).toHaveAttribute("href", "/courses");
  expect(screen.queryByRole("link", { name: "Kursübersicht" })).toBeNull();
});

it("searches beyond the course overview, applies all three filters and preserves scoped file actions", async () => {
  fixture.materials = [
    {
      id: "a",
      course_id: "older",
      course_title: "Older course outside the dashboard",
      name: "Workshop.pdf",
      category: "material",
      version: 1,
      can_upload: false,
    },
    {
      id: "b",
      course_id: upcomingId,
      course_title: "Upcoming course",
      name: "Workshop report.pdf",
      category: "report",
      version: 2,
      can_upload: true,
    },
  ];
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MemoryRouter initialEntries={["/learning?view=materials"]}>
        <LearningHubPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Workshop.pdf")).toBeVisible();
  const course = screen.getByRole("combobox", { name: "Nach Kurs filtern" });
  const search = screen.getByRole("searchbox");
  fireEvent.change(search, { target: { value: "workshop" } });
  expect(
    await screen.findByRole("button", { name: "Workshop.pdf herunterladen" }),
  ).toBeVisible();
  fireEvent.change(screen.getByRole("combobox", { name: "Dokumentart" }), {
    target: { value: "report" },
  });
  expect(await screen.findByText("Workshop report.pdf")).toBeVisible();
  expect(screen.queryByText("Workshop.pdf")).toBeNull();

  fireEvent.change(course, { target: { value: upcomingId } });
  expect(
    await screen.findByRole("link", { name: "Neue Kursdatei freigeben" }),
  ).toHaveAttribute(
    "href",
    `/courses/${upcomingId}/workspace#course-materials`,
  );
  expect(fixture.calls.at(-1)).toEqual({
    p_course_id: upcomingId,
    p_search: "workshop",
    p_category: "report",
    p_offset: 0,
  });
  fireEvent.change(search, { target: { value: "missing" } });
  expect(
    await screen.findByText("Keine passenden Dateien gefunden."),
  ).toBeVisible();
});

it("validates catalogue tags and preserves unsaved input on a revision conflict", async () => {
  await i18n.changeLanguage("en");
  const file = {
    id: "a",
    course_id: "soon",
    course_title: "Fictional course",
    name: "Workshop.pdf",
    category: "material",
    version: 1,
    can_upload: true,
    can_edit_metadata: true,
    metadata_revision: 1,
    metadata: {
      title: "First metadata",
      description: "",
      subject: "",
      licence: "",
      language: "en" as const,
      tags: ["Linux"],
    },
  };
  fixture.materials = [file];
  fixture.revise.mockImplementationOnce(async () => {
    fixture.materials = [
      {
        ...file,
        metadata_revision: 2,
        metadata: { ...file.metadata, title: "Newer metadata" },
      },
    ];
    return { error: { code: "PT409" } };
  });
  fixture.revise.mockImplementationOnce(async () => {
    fixture.materials = [
      {
        ...file,
        metadata_revision: 3,
        metadata: { ...file.metadata, title: "Reviewed metadata" },
      },
    ];
    return { error: null };
  });

  render(
    <QueryClientProvider client={new QueryClient()}>
      <MemoryRouter initialEntries={["/learning?view=materials"]}>
        <LearningHubPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  const edit = await screen.findByRole("button", { name: "Edit metadata" });
  fireEvent.click(edit);
  const title = screen.getByRole("textbox", { name: "Title" });
  const tags = screen.getByRole("textbox", { name: "Tags" });
  const save = screen.getByRole("button", { name: "Save metadata" });
  fireEvent.change(title, { target: { value: "  My notes  " } });
  fireEvent.change(tags, { target: { value: "Linux, linux" } });
  fireEvent.click(save);
  expect(tags).toHaveAttribute("aria-invalid", "true");
  expect(fixture.revise).not.toHaveBeenCalled();

  fireEvent.change(tags, { target: { value: " Linux , Storage " } });
  fireEvent.click(save);
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "The metadata has changed",
  );
  expect(title).toHaveValue("  My notes  ");
  expect(save).toBeDisabled();
  expect(fixture.revise).toHaveBeenCalledWith({
    p_resource_id: file.id,
    p_expected_revision: 1,
    p_metadata: {
      ...file.metadata,
      title: "My notes",
      tags: ["Linux", "Storage"],
    },
  });

  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(edit).toHaveFocus();
  await screen.findByRole("heading", { name: "Newer metadata" });
  fireEvent.click(edit);
  fireEvent.change(screen.getByRole("textbox", { name: "Title" }), {
    target: { value: "Reviewed metadata" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Save metadata" }));
  await screen.findByText("The metadata was saved.");
  expect(
    await screen.findByRole("heading", { name: "Reviewed metadata" }),
  ).toBeVisible();
  expect(fixture.revise.mock.lastCall?.[0].p_expected_revision).toBe(2);
});

it("paginates matching files and uses the result to filter a course outside the overview", async () => {
  fixture.materials = Array.from({ length: 25 }, (_, index) => ({
    id: String(index),
    course_id: "older",
    course_title: "Outside dashboard",
    name: `Handout-${index}.pdf`,
    category: "material",
    version: 1,
    can_upload: false,
  }));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MemoryRouter initialEntries={["/learning?view=materials"]}>
        <LearningHubPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  fireEvent.click(
    await screen.findByRole("button", { name: "Weitere Dateien laden" }),
  );
  expect(await screen.findByText("Handout-24.pdf")).toBeVisible();
  expect(screen.getByText("Handout-0.pdf")).toBeVisible();
  expect(fixture.calls.at(-1)?.p_offset).toBe(24);
  fireEvent.click(
    screen.getByRole("button", { name: "Nur diesen Kurs anzeigen" }),
  );
  expect(await screen.findByText("Handout-0.pdf")).toBeVisible();
  expect(
    screen.getByRole("combobox", { name: "Nach Kurs filtern" }),
  ).toHaveValue("older");
  expect(
    screen.queryByRole("link", { name: "Neue Kursdatei freigeben" }),
  ).toBeNull();
  expect(fixture.calls.at(-1)?.p_course_id).toBe("older");
});

it("hides the material already shown when a continuation reports permission revocation", async () => {
  fixture.materials = Array.from({ length: 25 }, (_, index) => ({
    id: String(index),
    course_id: "older",
    course_title: "Restricted course",
    name: `Restricted-${index}.pdf`,
    category: "material",
    version: 1,
    can_upload: false,
  }));
  fixture.nextPageForbidden = true;
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MemoryRouter initialEntries={["/learning?view=materials"]}>
        <LearningHubPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Restricted-0.pdf")).toBeVisible();
  fireEvent.click(
    screen.getByRole("button", { name: "Weitere Dateien laden" }),
  );
  expect(await screen.findByRole("alert")).toBeVisible();
  expect(screen.queryByText("Restricted-0.pdf")).not.toBeInTheDocument();
  expect(
    screen.getByRole("button", { name: "Erneut versuchen" }),
  ).toBeVisible();
});

it("archives and restores a versioned master while returning focus to the catalogue filter", async () => {
  await i18n.changeLanguage("en");
  fixture.roles = ["lecturer"];
  fixture.materials = [
    {
      id: "archive-fixture",
      course_id: "soon",
      course_title: "Upcoming course",
      name: "Historic sample.txt",
      category: "material",
      version: 2,
      can_upload: false,
      can_edit_metadata: true,
      metadata_revision: 1,
      metadata: {
        title: "Sample",
        description: "Exact fixture",
        subject: "",
        licence: "",
        language: "en",
        tags: [],
        library_master: true,
      },
    },
  ];
  fixture.revise.mockImplementation(
    async ({ p_metadata, p_expected_revision }) => {
      fixture.materials = [
        {
          ...fixture.materials[0],
          metadata_revision: p_expected_revision + 1,
          metadata: p_metadata,
        },
      ];
      return { error: null };
    },
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MemoryRouter initialEntries={["/learning?view=materials"]}>
        <LearningHubPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  fireEvent.click(await screen.findByText("Manage library entry"));
  fireEvent.click(screen.getByRole("button", { name: "Archive in library" }));
  await screen.findByText("Library entry archived.");
  const filter = screen.getByLabelText("Document category");
  expect(filter).toHaveFocus();
  expect(fixture.revise).toHaveBeenLastCalledWith({
    p_resource_id: "archive-fixture",
    p_expected_revision: 1,
    p_metadata: expect.objectContaining({
      library_archived: true,
      library_master: true,
    }),
  });
  fireEvent.change(filter, { target: { value: "archived" } });
  fireEvent.click(await screen.findByText("Manage library entry"));
  fireEvent.click(screen.getByRole("button", { name: "Restore in library" }));
  await screen.findByText("Library entry restored.");
  expect(filter).toHaveFocus();
  fireEvent.change(filter, { target: { value: "master" } });
  expect(await screen.findByText("Historic sample.txt")).toBeVisible();
  expect(fixture.revise).toHaveBeenLastCalledWith({
    p_resource_id: "archive-fixture",
    p_expected_revision: 2,
    p_metadata: expect.objectContaining({
      library_archived: false,
      library_master: true,
    }),
  });
});
