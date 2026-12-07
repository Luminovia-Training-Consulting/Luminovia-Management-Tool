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
import { MemoryRouter } from "react-router-dom";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import { LearningPrograms } from "./learning-programs";
import type { LearningProgramDetail } from "./learning-program-schema";

const id = "ec948826-1e20-4d2b-832d-ab6872049d3e";
const organisation = "3454f620-3546-4b18-910d-b6513123f6ef";
const first = "5f45eb6a-76c7-4c2f-869c-77ad4269b457";
const second = "a66377ad-ad35-47d2-bc3f-33fb716f5e97";
const firstReceipt = "b585a406-3b4d-421e-8a13-817655fc466b";
const secondReceipt = "73b010dc-3e98-4f37-a0e4-a9d3e57ced12";
const fixture = vi.hoisted(() => ({
  detail: undefined as LearningProgramDetail | undefined,
  detailRead: undefined as Promise<void> | undefined,
  searches: [] as string[],
  context: vi.fn(),
  reads: vi.fn(),
  configure: vi.fn(),
  start: vi.fn(),
  save: vi.fn(),
  gate: vi.fn(),
  place: vi.fn(),
}));
vi.mock("../operations/company-lms-member-context", () => ({
  companyLmsMemberContextQuery: (actor: string) => ({
    queryKey: ["company-lms-member-context", actor],
    queryFn: fixture.context,
    retry: false,
  }),
}));
vi.mock("./learning-program-api", () => ({
  learningProgramsKey: (actor: string) => ["programmes", actor],
  learningProgramsQuery: (actor: string, args: { p_search?: string }) => ({
    queryKey: ["programmes", actor, args],
    queryFn: async () => {
      fixture.reads(args);
      if (args.p_search) fixture.searches.push(args.p_search);
      await fixture.detailRead;
      return {
        programs: [],
        detail: fixture.detail ?? null,
        organisations: [{ id: organisation, name: "Fictional Academy" }],
        courses: [
          { id: first, title: "Foundation", starts_at: null },
          { id: second, title: "Workshop", starts_at: null },
        ].filter((course) =>
          course.title
            .toLowerCase()
            .includes(args.p_search?.toLowerCase() ?? ""),
        ),
        candidates: [],
        writable: true,
      };
    },
  }),
  learningProgramClassProgressQuery: (actor: string, program: string) => ({
    queryKey: ["programmes", actor, "class-progress", program],
    queryFn: async () => [
      {
        class_id: first,
        class_name: "Class A",
        participants: 4,
        participants_completed: 2,
        module_slots: 8,
        modules_completed: 6,
      },
      {
        class_id: second,
        class_name: "Class B",
        participants: 5,
        participants_completed: 0,
        module_slots: 10,
        modules_completed: 1,
      },
    ],
  }),
  configureLearningProgramCurriculum: fixture.configure,
  startLearningProgramCourse: fixture.start,
  placeLearningProgramParticipant: fixture.place,
  saveLearningProgram: fixture.save,
  setLearningProgramPrerequisite: fixture.gate,
  enrolLearningProgram: vi.fn(),
}));

function mount(
  program?: string,
  create = false,
  audience: "company" | "participant" | "staff" = "staff",
  extra = "",
  academy = false,
) {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MemoryRouter
        initialEntries={[
          `/learning?view=programmes${create ? "&action=create" : ""}${program ? `&program=${program}` : ""}${extra}`,
        ]}
      >
        <LearningPrograms
          academy={academy}
          audience={audience}
          actor={id}
          allowCourseTemplates
        />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

const learner = (): LearningProgramDetail => ({
  id,
  title: "Fictional programme",
  organisation_name: "Fictional Academy",
  archived: false,
  organisation_id: organisation,
  sequential: true,
  version: 1,
  description: "",
  manage: false,
  can_write: false,
  can_edit: false,
  learner_name: "Fictional learner",
  roster: null,
  steps: null,
  progress: {
    completed: 0,
    total: 2,
    completed_at: null,
    steps: [
      {
        course_id: first,
        title: "Foundation",
        receipt_id: null,
        state: "in_progress",
        can_open: true,
      },
      {
        course_id: second,
        title: "Workshop",
        receipt_id: null,
        state: "locked",
        can_open: false,
      },
    ],
  },
});

beforeEach(async () => {
  vi.clearAllMocks();
  fixture.detail = undefined;
  fixture.searches = [];
  fixture.detailRead = undefined;
  fixture.configure.mockReset();
  fixture.start.mockResolvedValue(undefined);
  fixture.save.mockResolvedValue(id);
  fixture.place.mockResolvedValue(undefined);
  await i18n.changeLanguage("de");
});
afterEach(cleanup);

it("saves an ordered programme of distinct selected course runs", async () => {
  mount();
  fireEvent.click(
    await screen.findByRole("button", { name: "Programm anlegen" }),
  );
  fireEvent.change(screen.getByLabelText("Programmtitel"), {
    target: { value: "Fictional teaching programme" },
  });
  const picker = await screen.findByLabelText("Kursdurchlauf");
  for (const course of [second, first]) {
    fireEvent.change(picker, { target: { value: course } });
    fireEvent.click(screen.getByRole("button", { name: "Kurs hinzufügen" }));
  }
  const summary = screen.getByLabelText("Kursaktionen für Foundation");
  const actions = summary.closest("details")!;
  fireEvent.click(summary);
  expect(actions).toHaveAttribute("open");
  fireEvent.click(within(actions).getByRole("button", { name: "Nach oben" }));
  fireEvent.click(screen.getByRole("button", { name: "Programm speichern" }));
  await waitFor(() =>
    expect(fixture.save).toHaveBeenCalledWith(
      {
        p_program_id: expect.any(String),
        p_organisation_id: organisation,
        p_title: "Fictional teaching programme",
        p_description: "",
        p_sequential: true,
        p_course_ids: [first, second],
        p_archived: false,
        p_expected_version: 0,
      },
      expect.anything(),
    ),
  );
});

it("queries the settled course search and adds its sole match from the keyboard", async () => {
  vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
  try {
    mount(undefined, true);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(50);
    });
    const search = screen.getByRole("searchbox", {
      name: "Veröffentlichte Kurse suchen",
    });
    for (const term of ["F", "Fo", "Foun"]) {
      fireEvent.change(search, { target: { value: term } });
      expect(screen.queryByRole("option", { name: "Workshop" })).toBeNull();
      await act(async () => {
        await vi.advanceTimersByTimeAsync(40);
      });
    }
    expect(fixture.searches).toEqual([]);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(300);
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(10);
    });
    expect(fixture.searches).toEqual(["Foun"]);
    expect(screen.getByLabelText("Kursdurchlauf")).toHaveValue(first);
    expect(fireEvent.keyDown(search, { key: "Enter" })).toBe(false);
    expect(
      screen.getByText("1 ausgewählt · 2 bis 30 Kurse pro Programm"),
    ).toBeVisible();
    expect(
      screen.getByText(/Für diese Suche sind keine weiteren/),
    ).toBeVisible();
    expect(fireEvent.keyDown(search, { key: "Enter" })).toBe(false);
    expect(fixture.save).not.toHaveBeenCalled();
  } finally {
    vi.useRealTimers();
  }
});

it("preserves local programme edits after a revision conflict and reloads the reviewed version explicitly", async () => {
  const prior = {
    ...learner(),
    manage: true,
    can_write: true,
    can_edit: true,
    progress: null,
    steps: [
      { course_id: first, title: "Foundation" },
      { course_id: second, title: "Workshop" },
    ],
  };
  fixture.detail = prior;
  fixture.save.mockImplementationOnce(async () => {
    fixture.detail = { ...prior, title: "Server revision", version: 2 };
    throw Object.assign(new Error("conflict"), { code: "PT409" });
  });
  mount(id);
  fireEvent.click(
    await screen.findByRole("button", { name: "Programm bearbeiten" }),
  );
  expect(
    await screen.findByRole("link", { name: /Kurs aus Vorlage/ }),
  ).toBeVisible();
  fireEvent.change(screen.getByLabelText("Programmtitel"), {
    target: { value: "Local revision" },
  });
  const save = screen.getByRole("button", { name: "Programm speichern" });
  fireEvent.click(save);
  await screen.findByText(/Das Programm wurde inzwischen geändert/);
  expect(fixture.save).toHaveBeenCalledWith(
    expect.objectContaining({
      p_expected_version: 1,
      p_title: "Local revision",
    }),
    expect.anything(),
  );
  expect(screen.getByLabelText("Programmtitel")).toHaveValue("Local revision");
  expect(save).toBeDisabled();
  fireEvent.click(
    screen.getByRole("button", { name: "Aktuellen Stand übernehmen" }),
  );
  expect(screen.getByLabelText("Programmtitel")).toHaveValue("Server revision");
  fireEvent.change(screen.getByLabelText("Beschreibung"), {
    target: { value: "Updated description" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Programm speichern" }));
  await waitFor(() =>
    expect(fixture.save).toHaveBeenLastCalledWith(
      expect.objectContaining({
        p_expected_version: 2,
        p_title: "Server revision",
        p_description: "Updated description",
      }),
      expect.anything(),
    ),
  );
});

it("looks up only the completed participant search and hides the previous roster while waiting", async () => {
  vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
  try {
    fixture.detail = {
      ...learner(),
      manage: true,
      progress: null,
      roster: [
        {
          id: first,
          name: "Fictional roster entry",
          active: true,
          progress: { completed: 0, total: 2, completed_at: null, steps: [] },
        },
      ],
    };
    mount(id);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(50);
    });
    const search = screen.getByRole("searchbox", {
      name: "Person nach Name oder Kennung suchen",
    });
    expect(screen.getByText("Fictional roster entry")).toBeVisible();
    for (const term of ["F", "Fi", "Fictional"]) {
      fireEvent.change(search, { target: { value: term } });
      await act(async () => {
        await vi.advanceTimersByTimeAsync(50);
      });
    }
    expect(fixture.searches).toEqual([]);
    expect(screen.queryByText("Fictional roster entry")).toBeNull();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(210);
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(10);
    });
    expect(fixture.searches).toEqual(["Fictional"]);
    expect(screen.getByText("Fictional roster entry")).toBeVisible();
  } finally {
    vi.useRealTimers();
  }
});

it("waits for the published version before allowing the curriculum to reopen", async () => {
  const manage = {
    ...learner(),
    manage: true,
    can_write: true,
    can_edit: true,
    progress: null,
    steps: [
      { course_id: first, title: "Foundation" },
      { course_id: second, title: "Workshop" },
    ],
  };
  fixture.detail = manage;
  let releaseRefresh!: () => void;
  fixture.configure.mockImplementationOnce(async () => {
    fixture.detailRead = new Promise<void>((resolve) => {
      releaseRefresh = resolve;
    });
  });
  mount(id);
  const edit = () =>
    screen.getByRole("button", { name: "Lehrplan bearbeiten" });
  fireEvent.click(
    await screen.findByRole("button", { name: "Lehrplan bearbeiten" }),
  );
  fireEvent.change(await screen.findByLabelText("Lernziele des Programms"), {
    target: { value: "Published programme objectives" },
  });
  fireEvent.click(
    screen.getByRole("button", { name: "Lehrplan veröffentlichen" }),
  );

  await screen.findByText("Die Lehrplanfassung wurde veröffentlicht.");
  expect(edit()).toBeDisabled();
  fixture.detail = {
    ...manage,
    version: 2,
    curriculum: {
      revision: 1,
      overview: "Published programme objectives",
      elective_count: 0,
      steps: {
        [first]: { required: true, objectives: "", remediation: "" },
        [second]: { required: true, objectives: "", remediation: "" },
      },
    },
  };
  releaseRefresh();
  await waitFor(() => expect(edit()).toBeEnabled());
  fireEvent.click(edit());
  expect(await screen.findByLabelText("Lernziele des Programms")).toHaveValue(
    "Published programme objectives",
  );
  expect(
    screen.getByRole("button", { name: "Lehrplan zurücksetzen" }),
  ).toBeEnabled();
});

it("shows locked prerequisites without exposing a link or completion proof", async () => {
  fixture.detail = learner();
  fixture.detail.progress!.steps[1].prerequisites = {
    mode: "any",
    items: [
      {
        position: 1,
        title: "Fictional foundation to complete",
        completed: false,
      },
    ],
  };
  mount(id);
  expect(
    await screen.findByText("Fictional foundation to complete"),
  ).toBeVisible();
  expect(await screen.findByText(/Voraussetzungen offen/)).toBeVisible();
  expect(
    screen.getByRole("link", { name: "Kurs öffnen" }).getAttribute("href"),
  ).toContain(first);
  expect(screen.queryByText("Programmabschluss")).toBeNull();
  expect(
    screen.queryByRole("button", { name: "Kurs freischalten" }),
  ).toBeNull();
});

it("activates the exact course when server progress reports its prerequisites complete", async () => {
  const view = learner();
  view.progress!.completed = 1;
  view.progress!.steps[0].state = "completed";
  view.progress!.steps[0].receipt_id = firstReceipt;
  view.progress!.steps[1].state = "ready";
  fixture.detail = view;
  await i18n.changeLanguage("en");
  mount(id);
  fireEvent.click(await screen.findByRole("button", { name: "Unlock course" }));
  await waitFor(() =>
    expect(fixture.start).toHaveBeenCalledWith(
      { p_program_id: id, p_course_id: second },
      expect.anything(),
    ),
  );
});

it("renders the whole programme proof only when the server validates every course receipt", async () => {
  const view = learner();
  view.progress!.completed = 2;
  view.progress!.completed_at = "2026-11-24T02:00:00Z";
  view.progress!.steps.forEach((step, index) => {
    step.state = "completed";
    step.receipt_id = [firstReceipt, secondReceipt][index];
    step.can_open = true;
  });
  fixture.detail = view;
  mount(id);
  expect(
    await screen.findByRole("heading", { name: "Programmabschluss" }),
  ).toBeVisible();
  expect(screen.getByText(new RegExp(secondReceipt))).toBeVisible();
  expect(
    screen.getByRole("button", {
      name: "Nachweis drucken / als PDF speichern",
    }),
  ).toBeVisible();
});

it("shows correct class totals and filters the manager view without changing enrolments", async () => {
  fixture.detail = {
    ...learner(),
    manage: true,
    learner_name: null,
    progress: null,
    roster: [],
  };
  mount(id);
  expect(
    await screen.findByRole("heading", {
      name: "Gesamtfortschritt pro Klasse",
    }),
  ).toBeVisible();
  expect(
    await screen.findByText(
      "2 von 4 Teilnehmenden haben das Programm abgeschlossen.",
    ),
  ).toBeVisible();
  expect(screen.getByText("6 von 8 Kursabschlüssen erreicht.")).toBeVisible();
  expect(screen.getByRole("heading", { name: "Class B" })).toBeVisible();
  fireEvent.change(screen.getByLabelText("Klasse filtern"), {
    target: { value: second },
  });
  expect(screen.queryByRole("heading", { name: "Class A" })).toBeNull();
  expect(screen.getByText("1 von 10 Kursabschlüssen erreicht.")).toBeVisible();
});

it("saves the existing membership version when changing a learner's class", async () => {
  const current = learner();
  fixture.detail = {
    ...current,
    manage: true,
    can_write: true,
    progress: null,
    learner_name: null,
    classes: [
      { id: first, name: "Class A" },
      { id: second, name: "Class B" },
    ],
    roster: [
      {
        id,
        name: "Fictional learner",
        active: true,
        placement: { class_id: first, version: 4 },
        progress: current.progress!,
      },
    ],
  };
  mount(id);
  fireEvent.change(
    await screen.findByLabelText("Person für Klassenzuordnung"),
    { target: { value: id } },
  );
  expect(screen.getByLabelText("Klasse für die Person")).toHaveValue(first);
  fireEvent.change(screen.getByLabelText("Klasse für die Person"), {
    target: { value: second },
  });
  fireEvent.click(
    screen.getByRole("button", { name: "Klassenzuordnung speichern" }),
  );
  await waitFor(() =>
    expect(fixture.place).toHaveBeenCalledWith(
      {
        p_organisation_id: organisation,
        p_user_id: id,
        p_class_id: second,
        p_expected_version: 4,
      },
      expect.anything(),
    ),
  );
});

it("opens programme authoring directly and keeps the editor open when selecting a course template", async () => {
  mount(undefined, true);
  const template = await screen.findByRole("link", {
    name: /Kurs aus Vorlage/,
  });
  expect(template).toHaveAttribute(
    "href",
    `/courses?tab=templates&company=${organisation}`,
  );
  expect(template).toHaveAttribute("target", "_blank");
  fireEvent.click(
    screen.getByRole("button", { name: /Übersicht|Schließen|Zurück/ }),
  );
  expect(
    await screen.findByRole("button", { name: "Programm anlegen" }),
  ).toBeVisible();
});

it("uses only the freshly resolved company for authorship even with a foreign company URL", async () => {
  fixture.context.mockResolvedValue({
    state: "company",
    company: { id: organisation, name: "Fictional Academy" },
  });
  mount(
    undefined,
    true,
    "company",
    `&company=${second}&organisation=${second}`,
  );
  expect(await screen.findByText(/Fictional Academy/)).toBeVisible();
  expect(document.querySelector("#programme-company")).toBeNull();
  expect(fixture.reads).toHaveBeenCalled();
  for (const [args] of fixture.reads.mock.calls)
    expect(args.p_organisation_id).toBe(organisation);
});

it.each([
  ["ambiguous", "ambiguousCompany"],
  ["none", "missingCompany"],
])(
  "keeps programme requests dormant for %s membership",
  async (state, message) => {
    fixture.context.mockResolvedValue({ state });
    mount(id, false, "company", `&company=${second}`);
    expect(
      await screen.findByText(i18n.t(message, { ns: "learningPrograms" })),
    ).toBeVisible();
    expect(fixture.reads).not.toHaveBeenCalled();
  },
);

it("keeps a foreign detail out of all child reports and editors", async () => {
  fixture.context.mockResolvedValue({
    state: "company",
    company: { id: organisation, name: "Fictional Academy" },
  });
  fixture.detail = { ...learner(), organisation_id: second, manage: true };
  mount(id, false, "company");
  await screen.findByText(i18n.t("empty", { ns: "learningPrograms" }));
  expect(screen.queryByText("Fictional programme")).not.toBeInTheDocument();
});

it("never exposes the programme editor or company context to a participant creator link", async () => {
  mount(undefined, true, "participant");
  await screen.findByText(i18n.t("empty", { ns: "learningPrograms" }));
  expect(document.querySelector("#programme-title")).toBeNull();
  expect(fixture.context).not.toHaveBeenCalled();
});

it("resolves Academy authorship with the Academy programme projection", async () => {
  mount(undefined, true, "company", `&company=${second}`, true);
  expect(await screen.findByText(/Fictional Academy/)).toBeVisible();
  expect(fixture.context).not.toHaveBeenCalled();
  expect(fixture.reads.mock.calls[0][0]).toEqual({ p_search: "" });
  expect(
    fixture.reads.mock.calls
      .slice(1)
      .every(([args]) => args.p_organisation_id === organisation),
  ).toBe(true);
});

it("waits for verified membership and offers recovery if that read fails", async () => {
  let reject!: (reason: Error) => void;
  fixture.context.mockImplementationOnce(
    () =>
      new Promise((_resolve, fail) => {
        reject = fail;
      }),
  );
  mount(id, false, "company");
  await waitFor(() => expect(fixture.context).toHaveBeenCalledOnce());
  expect(screen.getByRole("status")).toHaveTextContent(i18n.t("loading"));
  expect(fixture.reads).not.toHaveBeenCalled();
  await act(async () => reject(new Error("Membership offline")));
  expect(await screen.findByRole("alert")).toBeVisible();
  expect(screen.getByRole("button", { name: i18n.t("retry") })).toBeVisible();
  expect(fixture.reads).not.toHaveBeenCalled();
});
