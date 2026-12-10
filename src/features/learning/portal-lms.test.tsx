/** Exercise the shared CMS LMS on fictional courses and current per-course authorities. */
import {
  cleanup,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes, useLocation } from "react-router-dom";
import { afterEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import { permissionsQuery, userRolesQuery } from "../../lib/queries";
import { courseDirectoryQuery } from "./api";
import { PortalLms } from "./portal-lms";

const roles = vi.hoisted(() => ({ value: ["client"] }));
const permissions = vi.hoisted(() => ({ value: [] as string[] }));
const navigationRead = vi.hoisted(() => vi.fn());
const directoryRead = vi.hoisted(() => vi.fn());
const pageCursor = { at: "2027-02-01T08:00:00Z", id: "course-one" };
const olderCourse = {
  id: "older-course",
  title: "Older fictional course beyond the first page",
  time_zone: "Europe/Berlin",
  organisation_name: "Fictional company",
};
function defaultDirectoryRead(search: string) {
  const term = search.toLowerCase();
  return {
    items: samples.filter(({ title, organisation_name, instructor_names }) =>
      [title, organisation_name, ...instructor_names].some((value) =>
        value?.toLowerCase().includes(term),
      ),
    ),
    next_cursor: null,
  };
}
const samples = [
  {
    id: "course-one",
    title: "Fictional cloud foundations",
    organisation_name: "Fictional company",
    starts_at: "2027-02-01T08:00:00Z",
    ends_at: "2027-02-01T13:00:00Z",
    time_zone: "Europe/Berlin",
    instructor_names: ["Fictional Lecturer"],
    syllabus: "Fictional lesson plan\nTwo practical exercises.",
    session_count: 3,
    elapsed_session_count: 1,
  },
  {
    id: "course-two",
    title: "Fictional technical writing",
    organisation_name: null,
    starts_at: null,
    ends_at: null,
    time_zone: "Europe/Berlin",
    instructor_names: [],
  },
];

vi.mock("./platform-lms-access", () => ({
  useInternalLmsAvailabilityQuery: () => ({ data: true }),
}));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: "fixture" } } }),
}));
vi.mock("../../lib/queries", () => ({
  userRolesQuery: () => ({
    queryKey: ["roles"],
    queryFn: async () => roles.value,
  }),
  permissionsQuery: () => ({
    queryKey: ["permissions"],
    queryFn: async () => permissions.value,
  }),
}));
vi.mock("./api", () => ({
  courseDirectoryQuery: (actor: string, search: string) => ({
    queryKey: ["courses", actor, "directory", search],
    queryFn: ({ pageParam }: { pageParam: typeof pageCursor | null }) =>
      directoryRead.getMockImplementation()
        ? directoryRead(search, pageParam)
        : defaultDirectoryRead(search),
    initialPageParam: null,
    getNextPageParam: (page: { next_cursor: typeof pageCursor | null }) =>
      page.next_cursor ?? undefined,
    staleTime: 15000,
  }),
  courseWorkspaceNavigationQuery: (
    actor: string,
    id: string,
    includeSyllabus: boolean,
  ) => ({
    queryKey: ["workspace", actor, id, includeSyllabus],
    queryFn: async () => {
      const current = await navigationRead(id, includeSyllabus);
      return { course: samples.find((row) => row.id === id), ...current };
    },
    staleTime: 0,
    refetchOnMount: "always",
  }),
}));
vi.mock("./learning-programs", () => ({
  LearningPrograms: ({
    actor,
    allowCourseTemplates,
  }: {
    actor: string;
    allowCourseTemplates: boolean;
  }) => (
    <p>
      Programme catalogue for {actor} ·{" "}
      {allowCourseTemplates ? "Templates available" : "Course selection only"}
    </p>
  ),
}));
vi.mock("../operations/company-lms-directory", () => ({
  CompanyLmsDirectory: ({ actor, view }: { actor: string; view: string }) => (
    <p>
      Company {view} for {actor}
    </p>
  ),
}));
vi.mock("./company-invitations", () => ({
  CompanyInvitations: () => <p>Fictional invitations</p>,
}));
vi.mock("../readiness/readiness", () => ({
  CourseReadinessPage: () => <h2>Fictional course checklist</h2>,
}));

afterEach(() => {
  cleanup();
  roles.value = ["client"];
  permissions.value = [];
  navigationRead.mockReset();
  directoryRead.mockReset();
});

function Destination() {
  const { pathname, hash } = useLocation();
  return <h1>{pathname + hash}</h1>;
}

function mount(
  path = "/lms",
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } }),
) {
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[path]}>
        <Routes>
          <Route path="/lms" element={<PortalLms />} />
          <Route path="/courses/:id/workspace" element={<Destination />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

it("shows the fresh course page immediately when returning from another LMS section", async () => {
  await i18n.changeLanguage("en");
  directoryRead.mockImplementation(defaultDirectoryRead);
  const user = userEvent.setup();
  const client = new QueryClient();
  await Promise.all([
    client.fetchQuery(userRolesQuery("fixture")),
    client.fetchQuery(permissionsQuery("fixture")),
    client.fetchInfiniteQuery(courseDirectoryQuery("fixture", "")),
  ]);
  mount("/lms", client);
  expect(screen.getByRole("heading", { name: samples[0].title })).toBeVisible();
  await user.click(screen.getByRole("link", { name: "Learning programmes" }));
  await screen.findByText(/Programme catalogue for fixture/);
  await user.click(screen.getByRole("link", { name: "Courses" }));
  expect(screen.getByRole("heading", { name: samples[0].title })).toBeVisible();
  expect(directoryRead).toHaveBeenCalledTimes(1);
});

it("lists company courses and retains the company-scoped programme catalogue", async () => {
  await i18n.changeLanguage("en");
  const user = userEvent.setup();
  mount();
  const cards = await screen.findByRole("region", { name: "Courses" });
  expect(
    await within(cards).findByRole("heading", { name: samples[0].title }),
  ).toBeVisible();
  expect(within(cards).getByText("Fictional company")).toBeVisible();
  expect(
    within(cards).getByRole("link", { name: "Course planning" }),
  ).toHaveAttribute("href", "/courses");
  expect(
    within(cards).getByRole("link", { name: /Open course · Fictional cloud/ }),
  ).toHaveAttribute("href", "/courses/course-one/workspace#course-overview");
  expect(cards.querySelectorAll("time")).toHaveLength(2);
  expect(within(cards).getByText(/Fictional Lecturer/)).toBeVisible();
  expect(within(cards).getByText("No instructor assigned yet")).toBeVisible();
  expect(
    within(cards).getByRole("progressbar", { name: "Schedule progress" }),
  ).toHaveAttribute("aria-valuetext", "1 of 3 scheduled sessions elapsed");
  expect(navigationRead).not.toHaveBeenCalled();
  const navigation = within(
    screen.getByRole("navigation", { name: "LMS sections" }),
  );
  await user.click(
    navigation.getByRole("link", { name: "Learning programmes" }),
  );
  expect(
    await screen.findByText(
      "Programme catalogue for fixture · Templates available",
    ),
  ).toBeVisible();
  await user.click(navigation.getByRole("link", { name: "Classes" }));
  expect(await screen.findByText("Company classes for fixture")).toBeVisible();
});

it("links company contacts to the scoped material library from course documents", async () => {
  await i18n.changeLanguage("en");
  navigationRead.mockResolvedValue({ access: { client: true } });
  mount("/lms?view=materials&course=course-one");
  expect(
    await screen.findByRole("link", { name: "Material library" }),
  ).toHaveAttribute("href", "/learning?view=materials");
});

it("resolves an older selected course even while the first search page is still loading", async () => {
  await i18n.changeLanguage("en");
  directoryRead.mockReturnValue(new Promise(() => {}));
  navigationRead.mockResolvedValue({
    course: olderCourse,
    access: { client: true },
    lms_enabled: true,
  });
  mount(`/lms?view=exams&course=${olderCourse.id}`);
  expect(
    await screen.findByRole("link", { name: "Open exams" }),
  ).toHaveAttribute("href", `/courses/${olderCourse.id}/workspace#course-exam`);
  expect(screen.getByRole("combobox", { name: "Choose a course" })).toHaveValue(
    olderCourse.id,
  );
  expect(navigationRead).toHaveBeenCalledWith(olderCourse.id, false);
});

it("finds other catalogue pages from the tool and never shows an action for a denied bookmark", async () => {
  await i18n.changeLanguage("en");
  const user = userEvent.setup();
  directoryRead.mockImplementation((search) => ({
    items: search ? [olderCourse] : samples,
    next_cursor: search ? null : pageCursor,
  }));
  navigationRead.mockRejectedValueOnce({ code: "42501" }).mockResolvedValue({
    course: olderCourse,
    access: { client: true },
    lms_enabled: true,
  });
  mount("/lms?view=exams&course=denied-course");
  expect(
    await screen.findByText(/The linked course is unavailable/),
  ).toBeVisible();
  expect(screen.queryByRole("link", { name: "Open exams" })).toBeNull();
  await user.type(
    screen.getByRole("searchbox", { name: "Search courses" }),
    "older",
  );
  await screen.findByRole("option", { name: /Older fictional course/ });
  expect(directoryRead).toHaveBeenCalledWith("older", null);
  await user.selectOptions(
    screen.getByRole("combobox", { name: "Choose a course" }),
    olderCourse.id,
  );
  expect(await screen.findByRole("link", { name: "Open exams" })).toBeVisible();
});

it("opens a bookmarked class only for the selected authorised course", async () => {
  await i18n.changeLanguage("en");
  roles.value = ["lecturer", "participant"];
  navigationRead.mockImplementation(async (id: string) => ({
    access: { staff: id === "course-one", learner: id === "course-two" },
    lms_enabled: id === "course-one",
  }));
  const user = userEvent.setup();
  mount("/lms?view=classes");
  await user.selectOptions(
    await screen.findByRole("combobox", { name: "Choose a course" }),
    "course-two",
  );
  expect(
    screen.getByRole("option", {
      name: /^2\/1\/27, 9:00 AM · Fictional cloud/,
    }),
  ).toHaveValue("course-one");
  expect(
    screen.getByRole("option", { name: "Fictional technical writing" }),
  ).toHaveValue("course-two");
  expect(await screen.findByText(/This section is unavailable/)).toBeVisible();
  expect(screen.queryByRole("link", { name: "Open class" })).toBeNull();
  await user.selectOptions(
    screen.getByRole("combobox", { name: "Choose a course" }),
    "course-one",
  );
  expect(
    await screen.findByRole("link", { name: "Open class" }),
  ).toHaveAttribute("href", "/courses/course-one/workspace#course-classes");
  expect(screen.queryByRole("link", { name: "Exams" })).toBeNull();
});

it("opens a bookmarked exam and hides the action when another course uses Standard", async () => {
  await i18n.changeLanguage("en");
  roles.value = ["lecturer", "participant"];
  navigationRead.mockImplementation(async (id: string) => ({
    access: { staff: id === "course-one", learner: id === "course-two" },
    lms_enabled: id === "course-one",
  }));
  const user = userEvent.setup();
  mount("/lms?view=exams&course=course-one");
  expect(
    await screen.findByRole("combobox", { name: "Choose a course" }),
  ).toHaveValue("course-one");
  expect(
    await screen.findByRole("link", { name: "Open exams" }),
  ).toHaveAttribute("href", "/courses/course-one/workspace#course-exam");
  expect(
    screen.getByRole("link", { name: "Open grading and results" }),
  ).toHaveAttribute(
    "href",
    "/courses/course-one/workspace#course-exam-results",
  );
  await user.selectOptions(
    screen.getByRole("combobox", { name: "Choose a course" }),
    "course-two",
  );
  expect(await screen.findByText(/This section is unavailable/)).toBeVisible();
});

it("shows the authorized syllabus for a company using a Standard course", async () => {
  await i18n.changeLanguage("en");
  navigationRead.mockResolvedValue({
    access: { client: true },
    lms_enabled: false,
  });
  mount("/lms?view=curriculum");
  await userEvent.selectOptions(
    await screen.findByRole("combobox", { name: "Choose a course" }),
    "course-one",
  );
  expect(
    await screen.findByRole("heading", { name: "Course syllabus" }),
  ).toBeVisible();
  expect(screen.getByText(/Two practical exercises/)).toBeVisible();
  expect(screen.getByRole("link", { name: "Course overview" })).toHaveAttribute(
    "href",
    "/courses/course-one/workspace#course-overview",
  );
  expect(
    screen.queryByRole("link", { name: "Open curriculum" }),
  ).not.toBeInTheDocument();
});

it.each([
  ["company", { client: true }, true],
  ["assigned instructor", { staff: true }, false],
])(
  "distinguishes the participants view from enrolment for a %s",
  async (_role, access, writable) => {
    await i18n.changeLanguage("en");
    roles.value = writable ? ["client"] : ["lecturer"];
    navigationRead.mockResolvedValue({
      access,
      has_sessions: true,
      lms_enabled: false,
    });
    mount("/lms?view=participants&course=course-one");
    expect(
      await screen.findByRole("link", { name: "Open participant list" }),
    ).toHaveAttribute(
      "href",
      "/courses/course-one/workspace#course-participants",
    );
    if (writable) {
      expect(
        screen.getByRole("link", { name: "Enrol participants" }),
      ).toHaveAttribute(
        "href",
        "/courses/course-one/workspace#course-enrolments",
      );
    } else {
      expect(
        screen.queryByRole("link", { name: "Enrol participants" }),
      ).not.toBeInTheDocument();
    }
  },
);

it.each(["/lms?view=participants", "/lms?view=participants&course=course-one"])(
  "does not load participant management from %s for a participant-only account",
  async (path) => {
    await i18n.changeLanguage("en");
    roles.value = ["participant"];
    mount(path);
    expect(
      await screen.findByRole("heading", {
        name: /This page could not be found/,
      }),
    ).toBeVisible();
    expect(navigationRead).not.toHaveBeenCalled();
  },
);

it("keeps own learning programmes available without the participant directory", async () => {
  await i18n.changeLanguage("en");
  roles.value = ["participant"];
  mount();
  const navigation = within(
    await screen.findByRole("navigation", { name: "LMS sections" }),
  );
  expect(
    navigation.getByRole("link", { name: "Learning programmes" }),
  ).toBeVisible();
  expect(
    navigation.queryByRole("link", { name: "Participants" }),
  ).not.toBeInTheDocument();
  expect(
    navigation.queryByRole("link", { name: "Course readiness" }),
  ).toBeNull();
});

it("opens a course group chat only for an accessible Premium workspace", async () => {
  await i18n.changeLanguage("en");
  roles.value = ["client"];
  navigationRead.mockImplementation(async (id: string) => ({
    access: { client: true },
    lms_enabled: id === "course-one",
  }));
  const user = userEvent.setup();
  mount("/lms?view=courseChat");
  const picker = await screen.findByRole("combobox", {
    name: "Choose a course",
  });
  await user.selectOptions(picker, "course-one");
  expect(
    await screen.findByRole("link", { name: "Open course chat" }),
  ).toHaveAttribute("href", "/courses/course-one/workspace#course-chat");
  await user.selectOptions(picker, "course-two");
  expect(await screen.findByText(/This section is unavailable/)).toBeVisible();
  expect(screen.queryByRole("link", { name: "Open course chat" })).toBeNull();
});

it("lets teaching staff search for a course and open its workspace directly", async () => {
  await i18n.changeLanguage("en");
  roles.value = ["lecturer"];
  const user = userEvent.setup();
  mount();
  const search = await screen.findByRole("searchbox", {
    name: "Search courses",
  });
  expect(
    screen.queryByRole("combobox", { name: "Choose a course" }),
  ).toBeNull();
  expect(
    screen.getByRole("link", { name: "Course readiness" }),
  ).toHaveAttribute("href", "/lms?view=readiness");
  await user.type(search, "nonexistent");
  expect(await screen.findByText("No matching courses.")).toBeVisible();
  await user.clear(search);
  await user.type(search, "Fictional Lecturer");
  const link = await screen.findByRole("link", {
    name: /Open course · Fictional cloud/,
  });
  expect(screen.queryByRole("heading", { name: samples[1].title })).toBeNull();
  await user.click(link);
  expect(
    await screen.findByRole("heading", {
      name: "/courses/course-one/workspace#course-overview",
    }),
  ).toBeVisible();
  expect(navigationRead).not.toHaveBeenCalled();
});

it("keeps the active courses visible until a compact readiness choice is confirmed", async () => {
  await i18n.changeLanguage("en");
  roles.value = ["lecturer"];
  const user = userEvent.setup();
  mount();
  const picker = await screen.findByRole("combobox", { name: "LMS section" });
  expect(picker).toHaveValue("courses");
  await user.selectOptions(picker, "readiness");
  expect(
    await screen.findByRole("heading", { name: samples[0].title }),
  ).toBeVisible();
  expect(
    screen.queryByRole("heading", { name: "Fictional course checklist" }),
  ).toBeNull();
  await user.click(screen.getByRole("button", { name: "Open LMS section" }));
  expect(
    await screen.findByRole("heading", { name: "Fictional course checklist" }),
  ).toBeVisible();
  expect(screen.getByRole("group", { name: "Course readiness" })).toHaveFocus();
  expect(picker).toHaveValue("readiness");
});

it.each([
  ["lecturer", { teacher: true, staff: true }, "Open attendance register"],
  ["client", { client: true }, "Open attendance register"],
  ["participant", { learner: true }, "Open my attendance"],
] as const)(
  "opens Standard attendance for a scoped %s",
  async (role, access, action) => {
    await i18n.changeLanguage("en");
    roles.value = [role];
    navigationRead.mockResolvedValue({
      access,
      has_sessions: true,
      lms_enabled: false,
    });
    mount("/lms?view=attendance&course=course-one");
    expect(await screen.findByRole("link", { name: action })).toHaveAttribute(
      "href",
      "/courses/course-one/workspace#course-register",
    );
    expect(
      screen.queryByRole("link", { name: "Review course closeout" }),
    ).toBeNull();
    if (role === "participant") {
      expect(
        screen.queryByRole("link", { name: "Open attendance register" }),
      ).toBeNull();
    }
  },
);

it("keeps an unknown course hidden when the exact navigation read denies it", async () => {
  await i18n.changeLanguage("en");
  navigationRead.mockRejectedValue({ code: "42501" });
  mount("/lms?view=attendance&course=unknown-course");
  expect(
    await screen.findByText(/The linked course is unavailable/),
  ).toBeVisible();
  expect(navigationRead).toHaveBeenCalledWith("unknown-course", false);
  expect(
    screen.queryByRole("link", { name: "Open attendance register" }),
  ).toBeNull();
});

it("uses the selected Premium course for a bookmarked grades view", async () => {
  await i18n.changeLanguage("en");
  roles.value = ["lecturer"];
  navigationRead.mockResolvedValue({
    access: { teacher: true, staff: true },
    lms_enabled: true,
    ended: true,
  });
  mount("/lms?view=grades&course=course-one");
  expect(
    await screen.findByRole("link", { name: "Open weighted grades" }),
  ).toHaveAttribute(
    "href",
    "/courses/course-one/workspace#course-weighted-gradebook",
  );
  expect(
    screen.getByRole("link", { name: "Open course evaluations" }),
  ).toHaveAttribute("href", "/courses/course-one/workspace#course-evaluations");
  expect(screen.getByRole("combobox", { name: "Choose a course" })).toHaveValue(
    "course-one",
  );
});

it("shows the company-wide instructor report to company contacts without granting it to learners", async () => {
  await i18n.changeLanguage("en");
  const user = userEvent.setup();
  mount("/lms?company=company-fixture");
  const link = await screen.findByRole("link", { name: "Instructor ratings" });
  expect(link).toHaveAttribute("href", "/lms?view=instructorRatings");
  expect(link).toHaveAttribute("data-tone", "violet");
  await user.click(link);
  expect(await screen.findByText("Company ratings for fixture")).toBeVisible();
  cleanup();
  roles.value = ["participant"];
  mount("/lms?view=instructorRatings&company=company-fixture");
  expect(
    await screen.findByRole("heading", {
      name: /This page could not be found/,
    }),
  ).toBeVisible();
  expect(screen.queryByText("Company ratings for fixture")).toBeNull();
});

it("opens older courses by the native cursor and finds them directly through search", async () => {
  await i18n.changeLanguage("en");
  const user = userEvent.setup();
  directoryRead.mockImplementation((search, cursor) =>
    search || cursor
      ? { items: [olderCourse], next_cursor: null }
      : { items: [samples[0]], next_cursor: pageCursor },
  );
  mount();
  const more = await screen.findByRole("button", { name: "Load more courses" });
  expect(screen.queryByRole("heading", { name: olderCourse.title })).toBeNull();
  await user.click(more);
  expect(
    await screen.findByRole("heading", { name: olderCourse.title }),
  ).toBeVisible();
  expect(screen.getByRole("heading", { name: samples[0].title })).toBeVisible();
  const linkName = `Open course · ${olderCourse.title}`;
  const appended = screen.getByRole("link", { name: linkName });
  expect(appended).toHaveFocus();
  const hue = appended.closest("li")?.style.getPropertyValue("--course-hue");
  expect(hue).toBeTruthy();
  expect(directoryRead).toHaveBeenCalledWith("", pageCursor);
  await user.type(
    screen.getByRole("searchbox", { name: "Search courses" }),
    "older",
  );
  expect(
    await screen.findByRole("link", {
      name: `Open course · ${olderCourse.title}`,
    }),
  ).toHaveAttribute("href", "/courses/older-course/workspace#course-overview");
  await waitFor(() =>
    expect(directoryRead).toHaveBeenCalledWith("older", null),
  );
  expect(screen.queryByRole("heading", { name: samples[0].title })).toBeNull();
  expect(
    screen
      .getByRole("link", { name: linkName })
      .closest("li")
      ?.style.getPropertyValue("--course-hue"),
  ).toBe(hue);
});
