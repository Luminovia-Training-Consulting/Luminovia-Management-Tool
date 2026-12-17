/** Course workspace UI regressions use fictional course and audience projections. */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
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
import { CourseWorkspacePage } from "./learning";
import type { CourseWorkspace } from "./api";
import i18n from "../../lib/i18n";

const fake = vi.hoisted(() => ({
  rpc: vi.fn(),
  rpcHeader: vi.fn(),
  signingActor: "learner-a",
  signingToken: "",
  upload: vi.fn(),
  academyUpload: vi.fn(),
  workspace: {} as CourseWorkspace,
  series: null as unknown,
  error: null as unknown,
  meetingError: null as unknown,
  pending: undefined as Promise<unknown> | undefined,
  workspaceRead: undefined as Promise<void> | undefined,
  shareError: null as Error | null,
  learningReads: {} as Record<string, unknown>,
}));
vi.mock("./platform-lms-access", () => ({
  useInternalLmsAvailabilityQuery: () => ({ data: true }),
}));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({
    session: {
      user: { id: "learner-a" },
      access_token: token(nativeSession, "initial"),
    },
  }),
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    ...fake,
    auth: {
      getSession: async () => ({
        data: {
          session: {
            user: { id: fake.signingActor },
            access_token: fake.signingToken,
          },
        },
      }),
    },
    from: () => ({
      select: () => ({
        eq: async () => ({
          data: [
            {
              role: fake.workspace.access.learner ? "participant" : "lecturer",
            },
          ],
          error: null,
        }),
      }),
    }),
  }),
}));
vi.mock("../files/api", () => ({
  acceptedFiles: ".pdf",
  uploadDocument: fake.upload,
  uploadAcademyCourseMaterial: fake.academyUpload,
}));
vi.mock("./destinations", () => ({ CourseDestinations: () => null }));
type WorkspaceRpcArguments = {
  p_action?: string;
  p_projection?: string;
  p_lookup?: string;
};
const clients: QueryClient[] = [];
const nativeSession = "848a27f3-38f5-4d29-a41e-747af2355219";
const replacementSession = "ec2f32aa-b33d-4c16-bd5b-bbfe8029f70b";
const token = (sessionId: string, revision: string) =>
  `fixture.${btoa(JSON.stringify({ session_id: sessionId, aal: "aal1" }))}.${revision}`;

function fixture(): CourseWorkspace {
  return {
    id: "course-a",
    title: "Fictional course",
    description: "Shared safe description",
    syllabus: "Linux practice",
    time_zone: "Europe/Berlin",
    venue: "https://example.invalid/class",
    delivery_type: "online",
    ended: true,
    lms_enabled: true,
    access: {
      manager: false,
      teacher: true,
      learner: false,
      client: false,
      staff: true,
      lms_enabled: true,
    },
    settings_version: 0,
    contact: null,
    contact_options: [],
    sessions: [],
    preparation: [],
    resources: [],
    share_options: [],
    questions: [],
    notebook: { body: "My private draft", version: 2 },
    feedback: null,
    feedback_summary: null,
    quiz: null,
    completion: null,
    roster: [],
    attendance_history: [],
    repeat_request: null,
    exams: { required: false, version: null, can_edit: false, documents: [] },
  };
}

beforeEach(async () => {
  await i18n.changeLanguage("de");
  fake.workspace = fixture();
  fake.series = null;
  fake.error = null;
  fake.meetingError = null;
  fake.pending = undefined;
  fake.workspaceRead = undefined;
  fake.shareError = null;
  fake.learningReads = {
    course_scorm_packages: {
      packages: [],
      can_publish: true,
      can_complete: true,
    },
    course_h5p_packages: {
      packages: [],
      can_publish: true,
      can_complete: true,
    },
    course_content_studio: {
      can_edit: true,
      published_version: 0,
      published_content: { modules: [] },
      published_at: null,
      draft_version: 0,
      draft_base_version: 0,
      draft_content: null,
      versions: [],
    },
    course_exam_state: null,
    course_question_bank: { items: [], has_more: false },
    course_text_exam: {
      now: "2026-03-10T10:00:00Z",
      staff: true,
      can_write: true,
      can_author: true,
      head_revision: 0,
      versions: [],
      exam: null,
      submissions: [],
      has_more: false,
      attempt: null,
      review: null,
    },
  };
  fake.rpc
    .mockReset()
    .mockImplementation((name: string, args?: WorkspaceRpcArguments) => {
      if (name === "course_workspace" && args?.p_projection === "browser") {
        return {
          abortSignal: async () => ({
            data: { share_options: fake.learningReads.reviewed_options ?? [] },
            error: null,
          }),
        };
      }
      if (name === "course_exam_state" && args?.p_projection === "navigation") {
        const detail = fake.learningReads.course_exam_state as {
          required: boolean;
          published: boolean;
          open: boolean;
          can_grade: boolean;
          rows: unknown[];
        } | null;
        return {
          abortSignal: async () => ({
            data: detail && {
              required: detail.required,
              published: detail.published,
              open: detail.open,
              can_grade: detail.can_grade,
              has_rows: detail.rows.length > 0,
            },
            error: null,
          }),
        };
      }
      if (name === "course_series_for_run")
        return {
          abortSignal: async () => ({ data: fake.series, error: null }),
        };
      if (name === "training_delivery_view")
        return { abortSignal: async () => ({ data: null, error: null }) };
      if (name === "course_readiness")
        return { abortSignal: async () => ({ data: [], error: null }) };
      if (name === "get_my_permissions")
        return Promise.resolve({ data: [], error: null });
      if (name === "session_directory" && args?.p_lookup === "roles") {
        const request = {
          abortSignal: () => request,
          setHeader: () => request,
          then: (resolve: (v: unknown) => unknown) =>
            Promise.resolve({
              data: [
                fake.workspace.access.learner ? "participant" : "lecturer",
              ],
              error: null,
            }).then(resolve),
        };
        return request;
      }
      const request = {
        abortSignal: () => request,
        setHeader: (header: string, value: string) => {
          fake.rpcHeader(name, header, value);
          return request;
        },
        then: (resolve: (v: unknown) => unknown) =>
          Object.hasOwn(fake.learningReads, name)
            ? Promise.resolve({
                data: fake.learningReads[name],
                error: null,
              }).then(resolve)
            : name === "course_welcome_content"
              ? Promise.resolve({
                  data: {
                    version: 0,
                    description: "",
                    objectives: "",
                    joining_instructions: "",
                    published_at: null,
                  },
                  error: null,
                }).then(resolve)
              : name === "course_workspace"
                ? Promise.resolve(fake.workspaceRead).then(() =>
                    resolve({
                      data: fake.workspace,
                      error: fake.error,
                    }),
                  )
                : name === "set_course_meeting_link" ||
                    name === "set_course_company_platform"
                  ? Promise.resolve(fake.pending).then((data) => {
                      if (!fake.meetingError && data) {
                        fake.workspace = {
                          ...fake.workspace,
                          meeting_link: data as CourseWorkspace["meeting_link"],
                        };
                      }
                      return resolve({ data, error: fake.meetingError });
                    })
                  : name === "save_course_quiz_draft"
                    ? Promise.resolve({ data: 1, error: null }).then(resolve)
                    : name === "course_submissions"
                      ? Promise.resolve({
                          data: {
                            enabled: false,
                            can_manage: false,
                            can_upload: false,
                            entries: [],
                            next: null,
                          },
                          error: null,
                        }).then(resolve)
                      : name === "course_evaluations"
                        ? Promise.resolve({
                            data: {
                              completed: true,
                              writable: false,
                              targets: [],
                              mine: [],
                              summaries: [],
                            },
                            error: null,
                          }).then(resolve)
                        : [
                              "course_chat_rooms",
                              "course_enrolments",
                              "course_enrolment_candidates",
                            ].includes(name)
                          ? Promise.resolve({ data: [], error: null }).then(
                              resolve,
                            )
                          : Promise.resolve(
                              fake.pending ?? {
                                id:
                                  args?.p_action === "resource_share"
                                    ? "shared-version"
                                    : null,
                                saved: true,
                              },
                            ).then((data) =>
                              resolve({
                                data,
                                error:
                                  args?.p_action === "resource_share"
                                    ? fake.shareError
                                    : fake.error,
                              }),
                            ),
      };
      return request;
    });
  fake.signingActor = "learner-a";
  fake.signingToken = token(nativeSession, "initial");
  fake.rpcHeader.mockClear();
  fake.upload.mockReset();
  fake.academyUpload.mockReset();
});
afterEach(() => {
  cleanup();
  clients.splice(0).forEach((client) => client.clear());
  vi.restoreAllMocks();
});

function setup(hash = "", academy?: "active" | "grace") {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  clients.push(client);
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={["/courses/course-a/workspace" + hash]}>
        <Routes>
          <Route path="/learning" element={<p>Course list</p>} />
          <Route
            path="/courses/:id/workspace"
            element={<CourseWorkspacePage academy={academy} />}
          />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return client;
}

describe("connected course workspace", () => {
  it.each([true, false])(
    "shows the native teaching block for an assigned lecturer (Premium %s)",
    async (premium) => {
      fake.workspace.lms_enabled = premium;
      fake.workspace.access.lms_enabled = premium;
      fake.workspace.training_block_job_id =
        "c2100000-0000-4000-8000-000000000001";
      fake.learningReads.training_block_review = {
        job_id: fake.workspace.training_block_job_id,
        version: 3,
        status: "filled",
        title: "Fictional imported block",
        code: "FIC-42",
        department: "wirtschaft",
        provisional: false,
        document_status: "released",
        documents: [
          {
            name: "Released material.pdf",
            document_id: "document-a",
            document_version_id: "version-b",
          },
        ],
        sessions: [
          {
            starts_at: "2030-04-01T07:00:00Z",
            ends_at: "2030-04-01T08:30:00Z",
          },
        ],
        scheduled_minutes: 90,
        currency: "EUR",
        contact: "Luminovia Management",
        response: "none",
        eligibility: "unavailable",
        management: false,
        source_notes: {
          description_provenance: {
            nominal_duration_label: "Private nominal duration",
          },
        },
      };
      setup();
      expect(
        await screen.findByRole(
          "heading",
          { name: "Lehrblockdaten" },
          { timeout: 5000 },
        ),
      ).toBeVisible();
      expect(screen.getByText("FIC-42")).toBeVisible();
      expect(
        screen.getByText("90 Minuten geplante Unterrichtszeitfenster"),
      ).toBeVisible();
      expect(
        screen.getByRole("button", { name: "Released material.pdf" }),
      ).toBeVisible();
      expect(
        screen.getByRole("link", { name: "Zugehörigen Lehrauftrag öffnen" }),
      ).toHaveAttribute(
        "href",
        `/jobs/${fake.workspace.training_block_job_id}`,
      );
      expect(
        screen.queryByText(/Private nominal duration/),
      ).not.toBeInTheDocument();
    },
  );

  it("keeps teaching-block data out of the learner workspace", async () => {
    fake.workspace.access = {
      ...fake.workspace.access,
      manager: false,
      teacher: false,
      learner: true,
      staff: false,
    };
    fake.workspace.training_block_job_id =
      "c2100000-0000-4000-8000-000000000001";
    setup();
    expect(await screen.findByText(fake.workspace.description)).toBeVisible();
    expect(
      screen.queryByRole("heading", { name: "Lehrblockdaten" }),
    ).not.toBeInTheDocument();
    expect(fake.rpc).not.toHaveBeenCalledWith(
      "training_block_review",
      expect.anything(),
    );
  });

  it.each([true, false])(
    "opens company statistics only on demand (Premium %s)",
    async (premium) => {
      fake.workspace.lms_enabled = premium;
      fake.workspace.access = {
        manager: false,
        teacher: false,
        learner: false,
        client: true,
        staff: false,
        lms_enabled: premium,
      };
      fake.learningReads.course_statistics = {
        totals: {
          present: 0,
          absent: 0,
          excused: 0,
          elapsed_sessions: 0,
          participants: 0,
        },
        premium,
        completed: false,
        lecturers: [],
        participants: [],
        next_after: null,
      };
      setup();
      const navigation = await screen.findByRole("navigation", {
        name: "Bereiche im Kursraum",
      });
      const report = within(navigation).getByRole("link", {
        name: "Kursstatistik",
      });
      expect(
        fake.rpc.mock.calls.some(([name]) => name === "course_statistics"),
      ).toBe(false);
      await userEvent.click(report);
      expect(
        await screen.findByRole("heading", { name: "Kursstatistik" }),
      ).toBeVisible();
      await waitFor(() =>
        expect(fake.rpc).toHaveBeenCalledWith("course_statistics", {
          p_run_id: "course-a",
          p_after_user_id: null,
        }),
      );
    },
  );

  it("loads Academy course data only after the relevant workspace section is opened", async () => {
    fake.workspace.access.manager = true;
    const user = userEvent.setup();
    setup("", "active");
    const nav = await screen.findByRole("navigation", {
      name: "Bereiche im Kursraum",
    });
    const panels = [
      ["course-enrolments", "course_enrolments"],
      ["course-classes", "course_class_options"],
      ["course-instructors", "academy_course_instructor_candidates"],
      ["course-submissions", "course_submissions"],
      ["course-evaluations", "course_evaluations"],
      ["course-chat", "course_chat_rooms"],
    ];
    for (const [section, rpc] of panels) {
      expect(fake.rpc.mock.calls.map(([name]) => name)).not.toContain(rpc);
      await user.selectOptions(within(nav).getByRole("combobox"), section);
      expect(fake.rpc.mock.calls.map(([name]) => name)).not.toContain(rpc);
      await user.click(
        within(nav).getByRole("button", { name: "Bereich öffnen" }),
      );
      await waitFor(() =>
        expect(fake.rpc.mock.calls.map(([name]) => name)).toContain(rpc),
      );
    }
  });

  it("shows effective company contacts separately from a course override", async () => {
    const automatic = {
      name: "Fictional company contact",
      email: "company@example.invalid",
      phone: null,
    };
    const override = {
      name: "Fictional course contact",
      email: null,
      phone: "+49 1234",
    };
    const explicit = "65c34ff7-6b4a-4f20-ae36-54c3a472eefc";
    fake.workspace.access.manager = true;
    fake.workspace.contact = automatic;
    fake.workspace.contact_source = "company_single";
    fake.workspace.contact_options = [{ id: explicit, name: override.name }];
    const existing = fake.rpc.getMockImplementation()!;
    fake.rpc.mockImplementation((name: string, args) => {
      if (
        name === "course_workspace_action" &&
        args.p_action === "contact_select"
      ) {
        const selected = args.p_payload.contact_id;
        fake.workspace = {
          ...fake.workspace,
          selected_contact_id: selected,
          contact: selected ? override : automatic,
          contact_source: selected ? "course" : "company_single",
          settings_version: fake.workspace.settings_version + 1,
        };
        return Promise.resolve({ data: { saved: true }, error: null });
      }
      return existing(name, args);
    });

    setup();
    const user = userEvent.setup();
    const info = within(
      await screen.findByRole("region", {
        name: "Kursinformationen & Kontakt",
      }),
    );
    const selection = info.getByLabelText(
      "Unternehmenskontakt für diesen Kurs freigeben",
    );
    const save = info.getByRole("button", { name: "Speichern" });
    expect(
      info.getByText("Automatisch vom Unternehmen übernommen"),
    ).toBeVisible();
    expect(
      info.getByRole("link", { name: "E-Mail schreiben" }),
    ).toHaveAttribute("href", "mailto:company%40example.invalid");
    expect(selection).toHaveValue("");
    expect(save).toBeDisabled();
    await user.selectOptions(selection, explicit);
    await user.click(save);
    expect(await info.findByText("Für diesen Kurs festgelegt")).toBeVisible();
    expect(info.getByText(override.name, { selector: "strong" })).toBeVisible();
    expect(selection).toHaveValue(explicit);
    await user.selectOptions(selection, "");
    await user.click(save);
    expect(
      await info.findByText("Automatisch vom Unternehmen übernommen"),
    ).toBeVisible();
    expect(selection).toHaveValue("");
  });

  it("shows the company contact in the Standard workspace without the Premium editor", async () => {
    fake.workspace.lms_enabled = false;
    fake.workspace.access.lms_enabled = false;
    fake.workspace.access.manager = true;
    fake.workspace.contact = {
      name: "Fictional default contact",
      email: null,
      phone: null,
    };
    fake.workspace.contact_source = "company_default";

    setup();
    const info = within(
      await screen.findByRole("region", {
        name: "Kursinformationen & Kontakt",
      }),
    );
    expect(info.getByText("Fictional default contact")).toBeVisible();
    expect(info.getByText("Standardkontakt des Unternehmens")).toBeVisible();
    expect(info.queryByRole("combobox")).not.toBeInTheDocument();
  });

  it("updates the earliest active session in the course header at its actual boundaries", async () => {
    vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
    try {
      const now = Date.now();
      fake.workspace.ended = false;
      fake.workspace.sessions = [
        { id: "second", start: 3_000, end: 4_000 },
        { id: "first", start: 1_000, end: 2_000 },
      ].map(({ id, start, end }) => ({
        id,
        starts_at: new Date(now + start).toISOString(),
        ends_at: new Date(now + end).toISOString(),
        attendance: null,
        minutes: null,
        version: 0,
        can_check_in: false,
        can_verify: false,
      }));
      setup();
      await act(() => vi.advanceTimersByTimeAsync(100));
      expect(
        screen.getByText("Nächster Termin", { exact: true }),
      ).toBeVisible();
      await act(() => vi.advanceTimersByTimeAsync(900));
      expect(
        screen.getByText("Aktueller Termin", { exact: true }),
      ).toBeVisible();
      await act(() => vi.advanceTimersByTimeAsync(1_000));
      expect(
        screen.getByText("Nächster Termin", { exact: true }),
      ).toBeVisible();
      await act(() => vi.advanceTimersByTimeAsync(1_000));
      expect(
        screen.getByText("Aktueller Termin", { exact: true }),
      ).toBeVisible();
      await act(() => vi.advanceTimersByTimeAsync(1_000));
      expect(screen.queryByText("Nächster Termin", { exact: true })).toBeNull();
      expect(
        screen.queryByText("Aktueller Termin", { exact: true }),
      ).toBeNull();
      expect(
        fake.rpc.mock.calls.filter(([name]) => name === "course_workspace"),
      ).toHaveLength(1);
    } finally {
      vi.useRealTimers();
    }
  });

  it("opens the exact newly requested booking from the company course overview", async () => {
    vi.spyOn(window.navigator, "onLine", "get").mockReturnValue(true);
    fake.workspace.access = {
      ...fake.workspace.access,
      teacher: false,
      staff: false,
      client: true,
    };
    const originalId = "80000000-0000-4000-8000-000000000001";
    const newId = "80000000-0000-4000-8000-000000000002";
    fake.workspace.repeat_request = {
      id: originalId,
      sessions: [
        {
          starts_at: "2020-04-08T07:00:00+00:00",
          ends_at: "2020-04-08T15:00:00+00:00",
        },
      ],
    };
    const baselineRpc = fake.rpc.getMockImplementation()!;
    let receipt: string | null = null;
    fake.rpc.mockImplementation((name, args) =>
      name === "repeat_client_request"
        ? Promise.resolve({ data: receipt, error: null })
        : baselineRpc(name, args),
    );
    setup();
    const user = userEvent.setup();
    await user.click(await screen.findByText("Diesen Kurs erneut anfragen"));
    const submit = screen.getByRole("button", {
      name: "Neue Kursanfrage senden",
    });
    await user.click(submit);
    expect(
      await screen.findByText(/Die Änderung konnte nicht bestätigt werden/),
    ).toBeVisible();
    expect(
      screen.queryByRole("link", {
        name: "Anfrage im Unternehmensportal ansehen",
      }),
    ).toBeNull();
    receipt = newId;
    await user.click(submit);
    expect(
      await screen.findByRole("link", {
        name: "Anfrage im Unternehmensportal ansehen",
      }),
    ).toHaveAttribute("href", `/client?request=${newId}`);
    const attempts = fake.rpc.mock.calls.filter(
      ([name]) => name === "repeat_client_request",
    );
    expect(attempts).toHaveLength(2);
    expect(attempts[0][1]).toMatchObject({
      p_request_id: originalId,
      p_client_id: expect.any(String),
    });
    expect(attempts[1][1]).toEqual(attempts[0][1]);
  });

  it.each(["active", "grace"] as const)(
    "opens the saved series from the Academy course overview in %s",
    async (academy) => {
      vi.spyOn(window.navigator, "onLine", "get").mockReturnValue(true);
      fake.workspace.access.manager = true;
      const sessions = [
        {
          starts_at: "2030-04-08T07:00:00+00:00",
          ends_at: "2030-04-08T15:00:00+00:00",
        },
      ];
      fake.series = {
        revision: "a".repeat(64),
        time_zone: "Europe/Berlin",
        runs: [
          {
            id: "80000000-0000-4000-8000-000000000001",
            editable: true,
            pattern: null,
            sessions,
          },
          {
            id: "80000000-0000-4000-8000-000000000002",
            editable: false,
            pattern: null,
            sessions,
          },
        ],
      };
      const user = userEvent.setup();
      setup("#course-overview", academy);
      const active = academy === "active";
      await user.click(
        await screen.findByText(
          active ? "Serienmuster bearbeiten" : "Serienmuster ansehen",
          {},
          { timeout: 5000 },
        ),
      );
      expect(fake.rpc).toHaveBeenCalledWith("course_series_for_run", {
        p_course_id: "course-a",
      });
      if (active) {
        expect(
          screen.getByRole("checkbox", {
            name: "Muster für Durchlauf 1 ändern",
          }),
        ).toBeEnabled();
      } else {
        const firstRun = screen.getByText("Durchlauf 1");
        await user.click(firstRun);
        const currentDates = within(firstRun.closest("details")!).getByRole(
          "list",
          {
            name: "Aktuelle Termine",
          },
        );
        expect(currentDates).toBeVisible();
        expect(
          screen.queryByRole("checkbox", {
            name: "Muster für Durchlauf 1 ändern",
          }),
        ).toBeNull();
      }
      expect(
        fake.rpc.mock.calls.some(([name]) => name === "revise_course_series"),
      ).toBe(false);
    },
  );

  it.each(["active", "grace"] as const)(
    "shows the shared Standard workspace without the Premium exam query in Academy %s",
    async (academy) => {
      fake.workspace.lms_enabled = false;
      fake.workspace.access.manager = true;
      fake.workspace.learner_status = "completed";
      setup("", academy);
      expect(
        await screen.findByRole("heading", { name: "Fictional course" }),
      ).toBeVisible();
      expect(document.querySelector("#course-materials")).toBeInTheDocument();
      expect(document.querySelector("#course-exam")).toBeNull();
      expect(
        fake.rpc.mock.calls.some(([name]) => name === "course_exam_state"),
      ).toBe(false);
      if (academy === "grace") {
        expect(document.querySelector("#course-enrolments")).toBeNull();
      } else {
        expect(
          document.querySelector("#course-enrolments"),
        ).toBeInTheDocument();
      }
    },
  );

  it("reviews exact removable course files in a mixed selection and keeps the original files", async () => {
    fake.workspace.access.client = true;
    fake.workspace.access.staff = false;
    fake.workspace.access.teacher = false;
    fake.workspace.resources = [
      {
        id: "company-share",
        version_id: null,
        version: 1,
        name: "Company notes.pdf",
        sha256: null,
        category: "material",
        audience: "staff",
        acknowledged: false,
        ownership_kind: "company",
        can_download: false,
        can_remove: true,
      },
      {
        id: "other-share",
        version_id: "other-version",
        version: 1,
        name: "Other slides.pdf",
        sha256: null,
        category: "material",
        audience: "all",
        acknowledged: false,
        ownership_kind: "staff",
        can_remove: false,
      },
    ];
    const user = userEvent.setup();
    setup("#course-materials");
    await user.click(
      await screen.findByRole("checkbox", { name: "Alle Dateien auswählen" }),
    );
    expect(await screen.findByText("2 Dateien ausgewählt")).toBeVisible();
    await user.click(
      await screen.findByRole("button", { name: "Freigaben entfernen" }),
    );
    const review = within(
      await screen.findByRole("dialog", { name: "Freigaben entfernen" }),
    );
    expect(await review.findByText("Company notes.pdf")).toBeVisible();
    expect(review.queryByText("Other slides.pdf")).toBeNull();
    expect(
      review.getByText(/Die Originaldateien bleiben erhalten/),
    ).toBeVisible();
    expect(
      fake.rpc.mock.calls.some(
        ([, input]) => input?.p_action === "resource_remove",
      ),
    ).toBe(false);
    fake.pending = Promise.resolve({ id: "company-share" });
    await user.click(
      review.getByRole("button", { name: "Für 1 Datei bestätigen" }),
    );
    await waitFor(() =>
      expect(fake.rpc).toHaveBeenCalledWith("course_workspace_action", {
        p_run_id: "course-a",
        p_action: "resource_remove",
        p_payload: { id: "company-share" },
        p_expected_version: 0,
      }),
    );
    expect(fake.rpcHeader).toHaveBeenCalledWith(
      "course_workspace_action",
      "Authorization",
      `Bearer ${token(nativeSession, "initial")}`,
    );
    expect(
      await screen.findByText("1 bearbeitet, 0 fehlgeschlagen."),
    ).toBeVisible();
    expect(
      screen.getByRole("checkbox", {
        name: "Datei auswählen: Other slides.pdf",
      }),
    ).toBeChecked();
    expect(fake.rpc).not.toHaveBeenCalledWith(
      "request_permanent_deletion",
      expect.anything(),
    );
  });

  it.each([
    {
      action: "In der Bibliothek archivieren",
      metadata: { library_archived: true },
    },
    {
      action: "Schlagwort hinzufügen",
      metadata: { tags: ["existing", "seminar"] },
    },
  ])(
    "uses the reviewed catalogue revision for $action in the course",
    async ({ action, metadata }) => {
      fake.workspace.resources = [
        {
          id: "shared-course-file",
          version_id: "checked-file-version",
          version: 1,
          name: "Fictional material.pdf",
          sha256: null,
          category: "material",
          audience: "all",
          acknowledged: false,
          ownership_kind: "staff",
          can_remove: true,
        },
      ];
      fake.learningReads.search_course_materials = [
        {
          id: "shared-course-file",
          course_id: "course-a",
          course_title: "Fictional course",
          name: "Fictional material.pdf",
          can_edit_metadata: true,
          metadata_revision: 3,
          metadata: {
            title: "Existing title",
            description: "",
            subject: "",
            licence: "",
            language: "",
            tags: ["existing"],
          },
        },
      ];
      const user = userEvent.setup();
      setup("#course-materials");
      await user.click(
        await screen.findByRole("checkbox", {
          name: "Datei auswählen: Fictional material.pdf",
        }),
      );
      await user.click(screen.getByRole("button", { name: action }));
      const dialog = within(
        await screen.findByRole("dialog", { name: action }),
      );
      expect(await dialog.findByText("Fictional material.pdf")).toBeVisible();
      if ("tags" in metadata)
        await user.type(dialog.getByLabelText("Schlagwort"), "seminar");
      fake.pending = Promise.resolve(4);
      await user.click(
        dialog.getByRole("button", { name: "Für 1 Datei bestätigen" }),
      );
      await waitFor(() =>
        expect(fake.rpc).toHaveBeenCalledWith("set_course_material_metadata", {
          p_resource_id: "shared-course-file",
          p_expected_revision: 3,
          p_metadata: expect.objectContaining({
            title: "Existing title",
            ...metadata,
          }),
        }),
      );
      expect(
        await screen.findByText("1 bearbeitet, 0 fehlgeschlagen."),
      ).toBeVisible();
    },
  );

  it("uploads assigned academy material once and retries only the exact scoped share", async () => {
    fake.academyUpload.mockResolvedValue({
      status: "clean",
      current_version_id: "academy-version",
    });
    fake.pending = Promise.resolve({ id: "published-resource" });
    fake.shareError = new Error("share unavailable");
    const user = userEvent.setup();
    setup("#course-materials", "active");
    const fileInput = (await screen.findByLabelText(
      "Datei auswählen",
    )) as HTMLInputElement;
    await user.upload(
      fileInput,
      new File(["fictional"], "academy.pdf", { type: "application/pdf" }),
    );
    await user.selectOptions(
      document.getElementById("upload-resource-audience") as HTMLSelectElement,
      "participants",
    );
    fireEvent.submit(fileInput.form!);
    expect(await screen.findByText(/Dateiprüfung ist bestätigt/)).toBeVisible();
    fake.shareError = null;
    fireEvent.submit(fileInput.form!);
    expect(
      await screen.findByText(
        "Geprüfte Dateifassung für den Kurs freigegeben.",
      ),
    ).toBeVisible();
    expect(fake.academyUpload).toHaveBeenCalledExactlyOnceWith(
      expect.objectContaining({ name: "academy.pdf" }),
      "course-a",
      expect.any(String),
      expect.any(Function),
      "learner-a",
      expect.objectContaining({
        access_token: token(nativeSession, "initial"),
      }),
    );
    expect(fake.upload).not.toHaveBeenCalled();
    const shares = fake.rpc.mock.calls.filter(
      ([name]) => name === "academy_course_material_action",
    );
    expect(shares).toEqual(
      Array.from({ length: 2 }, () => [
        "academy_course_material_action",
        {
          p_run_id: "course-a",
          p_action: "resource_share",
          p_id: "academy-version",
          p_audience: "participants",
          p_category: "material",
        },
      ]),
    );
  });

  it.each(["manager", "client"] as const)(
    "offers the scanned Academy upload to the scoped %s",
    async (role) => {
      fake.workspace.access.teacher = false;
      fake.workspace.access[role] = true;
      fake.workspace.access.staff = role === "manager";
      setup("#course-materials", "active");
      expect(await screen.findByLabelText("Datei auswählen")).toBeVisible();
    },
  );

  it("does not offer the Academy material publisher to a learner", async () => {
    fake.workspace.access.teacher = false;
    fake.workspace.access.staff = false;
    fake.workspace.access.learner = true;
    setup("#course-materials", "active");
    expect(
      await screen.findByRole("heading", { name: "Fictional course" }),
    ).toBeVisible();
    expect(screen.queryByLabelText("Datei auswählen")).toBeNull();
  });

  it("does not offer the academy material picker to the assigned lecturer in grace", async () => {
    setup("#course-materials", "grace");
    expect(
      await screen.findByRole("heading", { name: "Fictional course" }),
    ).toBeVisible();
    expect(screen.queryByLabelText("Datei auswählen")).toBeNull();
  });
  it("publishes the company platform and suppresses a previously available direct link", async () => {
    fake.workspace.ended = false;
    fake.workspace.meeting_link = { url: null, version: 2, can_edit: true };
    fake.pending = Promise.resolve({
      url: null,
      version: 3,
      can_edit: true,
      company_platform: true,
    });
    const user = userEvent.setup();
    setup();
    await user.click(
      await screen.findByRole("button", { name: "Meetinglink bearbeiten" }),
    );
    await user.selectOptions(
      screen.getByRole("combobox", { name: "Online-Kursraum" }),
      "company",
    );
    expect(
      screen.queryByRole("textbox", { name: "Meetinglink (HTTPS)" }),
    ).not.toBeInTheDocument();
    await user.click(
      screen.getByRole("button", { name: "Meetinglink veröffentlichen" }),
    );
    expect(
      await screen.findByText("Unternehmen – eigene Plattform", {
        exact: true,
      }),
    ).toBeVisible();
    expect(
      screen.queryByRole("link", { name: "Unterrichtslink öffnen" }),
    ).not.toBeInTheDocument();
    expect(fake.rpc).toHaveBeenCalledWith("set_course_company_platform", {
      p_run_id: "course-a",
      p_expected_version: 2,
    });
  });
  it("publishes and clears the instructor's complete meeting URL after server confirmation", async () => {
    fake.workspace.ended = false;
    fake.workspace.meeting_link = { url: null, version: 0, can_edit: true };
    let confirm: (link: CourseWorkspace["meeting_link"]) => void = () => {};
    fake.pending = new Promise((resolve) => {
      confirm = resolve;
    });
    const url =
      "https://training.example.invalid:444/Join%20Now?pwd=fictional#room";
    const user = userEvent.setup();
    setup();
    await user.click(
      await screen.findByRole("button", { name: "Meetinglink bearbeiten" }),
    );
    const input = screen.getByRole("textbox", { name: "Meetinglink (HTTPS)" });
    const publish = screen.getByRole("button", {
      name: "Meetinglink veröffentlichen",
    });
    fireEvent.change(input, {
      target: { value: "https://user@training.example.invalid" },
    });
    expect(publish).toBeDisabled();
    expect(input).toHaveAccessibleDescription(
      "Gib einen HTTPS-Link mit Domainnamen und ohne eingebettete Zugangsdaten ein.",
    );
    fireEvent.change(input, { target: { value: url } });
    await user.click(publish);
    await waitFor(() =>
      expect(fake.rpc).toHaveBeenCalledWith("set_course_meeting_link", {
        p_run_id: "course-a",
        p_url: url,
        p_expected_version: 0,
      }),
    );
    expect(
      screen.getByRole("link", { name: "Unterrichtslink öffnen" }),
    ).toHaveAttribute("href", fake.workspace.venue);
    expect(
      screen.queryByText("Änderung auf dem Server gespeichert."),
    ).not.toBeInTheDocument();
    await act(async () => confirm({ url, version: 1, can_edit: true }));
    expect(
      await screen.findByRole("link", { name: "Unterrichtslink öffnen" }),
    ).toHaveAttribute("href", url);
    expect(
      await screen.findByText("Änderung auf dem Server gespeichert."),
    ).toBeVisible();
    await user.click(
      screen.getByRole("button", { name: "Meetinglink bearbeiten" }),
    );
    expect(
      screen.getByRole("textbox", { name: "Meetinglink (HTTPS)" }),
    ).toHaveValue(url);
    fake.pending = Promise.resolve({ url: null, version: 2, can_edit: true });
    await user.clear(
      screen.getByRole("textbox", { name: "Meetinglink (HTTPS)" }),
    );
    await user.click(
      screen.getByRole("button", { name: "Meetinglink veröffentlichen" }),
    );
    await waitFor(() =>
      expect(fake.rpc).toHaveBeenCalledWith("set_course_meeting_link", {
        p_run_id: "course-a",
        p_url: null,
        p_expected_version: 1,
      }),
    );
    await waitFor(() =>
      expect(
        screen.getByRole("link", { name: "Unterrichtslink öffnen" }),
      ).toHaveAttribute("href", fake.workspace.venue),
    );
  });

  it("retains the draft on a meeting conflict and reopens with the current server version", async () => {
    const url = "https://training.example.invalid/meeting";
    const changed = "https://training.example.invalid/current";
    fake.workspace.ended = false;
    fake.workspace.meeting_link = { url, version: 1, can_edit: true };
    const user = userEvent.setup();
    setup();
    await user.click(
      await screen.findByRole("button", { name: "Meetinglink bearbeiten" }),
    );
    const input = screen.getByRole("textbox", { name: "Meetinglink (HTTPS)" });
    const publish = screen.getByRole("button", {
      name: "Meetinglink veröffentlichen",
    });
    fireEvent.change(input, { target: { value: url + "-draft" } });
    fake.workspace = {
      ...fake.workspace,
      meeting_link: { url: changed, version: 2, can_edit: true },
    };
    fake.meetingError = { code: "PT409" };
    await user.click(publish);
    expect(
      await screen.findByText(
        "Der Meetinglink wurde zwischenzeitlich geändert. Schließe den Entwurf und öffne ihn erneut.",
      ),
    ).toBeVisible();
    expect(input).toHaveValue(url + "-draft");
    expect(publish).toBeDisabled();
    await waitFor(() =>
      expect(
        screen.getByRole("link", { name: "Unterrichtslink öffnen" }),
      ).toHaveAttribute("href", changed),
    );
    await user.click(
      screen.getByRole("button", { name: "Bearbeitung abbrechen" }),
    );
    await user.click(
      screen.getByRole("button", { name: "Meetinglink bearbeiten" }),
    );
    expect(
      screen.getByRole("textbox", { name: "Meetinglink (HTTPS)" }),
    ).toHaveValue(changed);
  });

  it("opens and copies the same current invitation for a learner with no edit controls", async () => {
    await i18n.changeLanguage("en");
    const url =
      "https://training.example.invalid/Join%20Now?pwd=fictional#room";
    fake.workspace.ended = false;
    fake.workspace.access = {
      manager: false,
      learner: true,
      teacher: false,
      client: false,
      staff: false,
      lms_enabled: true,
    };
    fake.workspace.meeting_link = { url, version: 1, can_edit: false };
    const user = userEvent.setup();
    setup();
    expect(
      await screen.findByRole("link", { name: "Open virtual classroom" }),
    ).toHaveAttribute("href", url);
    expect(
      screen.getByRole("link", { name: "Open teaching link" }),
    ).toHaveAttribute("href", url);
    await user.click(
      screen.getByRole("button", { name: "Copy teaching link" }),
    );
    expect(await navigator.clipboard.readText()).toBe(url);
    expect(
      screen.queryByRole("button", { name: "Edit meeting link" }),
    ).not.toBeInTheDocument();
  });
  it("shows teaching readiness for the assigned instructor with course shortcuts", async () => {
    fake.workspace.access = {
      manager: false,
      teacher: true,
      learner: false,
      client: false,
      staff: true,
      lms_enabled: true,
    };
    setup();
    const board = await screen.findByRole("region", {
      name: "Checkliste für die Kursdurchführung",
    });
    expect(within(board).getByText("Meetinglink vorhanden")).toBeVisible();
    expect(
      within(board).getByRole("link", { name: "Kursmaterial freigegeben" }),
    ).toHaveAttribute("href", "/courses/course-a/workspace#course-materials");
  });

  it("preserves deep links and limits learner navigation to current sections", async () => {
    fake.workspace.access = {
      manager: false,
      learner: true,
      teacher: false,
      client: false,
      staff: false,
      lms_enabled: true,
    };
    const user = userEvent.setup();
    setup("?legacy=learning#course-chat");
    const nav = await screen.findByRole("navigation", {
      name: "Bereiche im Kursraum",
    });
    expect(within(nav).getByRole("combobox")).toHaveValue("course-chat");
    await waitFor(() =>
      expect(document.getElementById("course-chat")).toHaveFocus(),
    );
    expect(nav.querySelector('[href$="#course-chat"]')).toHaveAttribute(
      "aria-current",
      "location",
    );
    expect(nav.querySelector('[href$="#course-exam"]')).toBeInTheDocument();
    expect(nav.querySelector('[href$="#course-register"]')).toBeNull();
    expect(nav.querySelector('[href$="#course-participants"]')).toBeNull();
    expect(nav.querySelector('[href$="#course-enrolments"]')).toBeNull();
    expect(nav.querySelector('[href$="#course-lesson-log"]')).toBeNull();
    await user.click(screen.getByRole("link", { name: "Materialien" }));
    expect(nav.querySelector('[href$="#course-materials"]')).toHaveAttribute(
      "aria-current",
      "location",
    );
    expect(nav.querySelector('[href$="#course-materials"]')).toHaveAttribute(
      "href",
      "/courses/course-a/workspace?legacy=learning#course-materials",
    );
    await waitFor(() =>
      expect(document.getElementById("course-materials")).toHaveFocus(),
    );
    expect(document.getElementById("course-chat")).toBeInTheDocument();
    await user.selectOptions(
      within(nav).getByRole("combobox"),
      "course-overview",
    );
    expect(document.getElementById("course-materials")).not.toHaveClass(
      "course-room-section-inactive",
    );
    await user.click(
      within(nav).getByRole("button", { name: "Bereich öffnen" }),
    );
    await waitFor(() =>
      expect(document.getElementById("course-overview")).toHaveFocus(),
    );
    expect(document.getElementById("course-chat")).toHaveClass(
      "course-room-section-inactive",
    );
  });

  it.each([false, true])(
    "shows no package panels on the old CMS materials link without publications (Premium: %s)",
    async (premium) => {
      fake.workspace.lms_enabled = premium;
      fake.workspace.access.lms_enabled = premium;
      setup("?legacy=learning#course-materials");
      await waitFor(() => {
        expect(fake.rpc).toHaveBeenCalledWith("course_scorm_packages", {
          p_run_id: "course-a",
        });
        expect(fake.rpc).toHaveBeenCalledWith("course_h5p_packages", {
          p_run_id: "course-a",
        });
      });
      expect(
        screen.queryByRole("heading", { name: "SCORM-Lernpakete" }),
      ).not.toBeInTheDocument();
      expect(
        screen.queryByRole("heading", { name: "Interaktive H5P-Aktivitäten" }),
      ).not.toBeInTheDocument();
      expect(
        screen.queryByText(/SCORM-1\.2-Paketprüfung/),
      ).not.toBeInTheDocument();
    },
  );

  it("keeps existing CMS packages usable without publishing controls", async () => {
    const catalogue = { can_publish: true, can_complete: true };
    fake.learningReads.course_scorm_packages = {
      ...catalogue,
      packages: [
        {
          id: "483fdf53-d5a8-40a6-b3d3-6eeb9185b52f",
          title: "Retained lesson package",
          sha256: "a".repeat(64),
          lessons: [{ id: "lesson", title: "First lesson" }],
          completed: [],
        },
      ],
    };
    fake.learningReads.course_h5p_packages = {
      ...catalogue,
      packages: [
        {
          id: "d704ddd7-2197-45ff-962d-8be3e076f176",
          title: "Retained practice",
          sha256: "a".repeat(64),
          progress: null,
        },
      ],
    };
    setup("#course-materials");
    expect(
      await screen.findByRole("option", { name: "Retained lesson package" }),
    ).toBeInTheDocument();
    expect(await screen.findByText("Retained practice")).toBeVisible();
    expect(
      screen.queryByText("H5P-Aktivität veröffentlichen"),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByText(/SCORM-1\.2-Paketprüfung/),
    ).not.toBeInTheDocument();
  });

  it("keeps SCORM and H5P authoring available to Academy staff", async () => {
    setup("#course-materials", "active");
    expect(
      await screen.findByRole("heading", { name: "SCORM-1.2-Paketprüfung" }),
    ).toBeVisible();
    expect(
      await screen.findByText("H5P-Aktivität veröffentlichen", { exact: true }),
    ).toBeVisible();
  });

  it("keeps new text exams and quiz package imports available to Academy staff", async () => {
    setup("#course-learning", "active");
    const user = userEvent.setup();
    await user.click(
      await screen.findByText(
        "Freitextprüfung",
        { exact: true },
        { timeout: 5000 },
      ),
    );
    expect(
      await screen.findByRole("textbox", { name: "Prüfungstitel" }),
    ).toBeVisible();
    await user.click(screen.getByText("Fragenbank", { exact: true }));
    expect(
      await screen.findByText(
        "H5P importieren",
        { exact: true },
        { timeout: 5000 },
      ),
    ).toBeVisible();
  });

  it("opens the native curriculum from its workspace navigation and previews the published module", async () => {
    fake.learningReads.course_content_studio = {
      ...(fake.learningReads.course_content_studio as object),
      published_version: 1,
      published_at: "2026-03-10T10:00:00Z",
      published_content: {
        modules: [
          {
            id: "483fdf53-d5a8-40a6-b3d3-6eeb9185b52f",
            title: "Published module",
            description: "",
            lessons: [],
          },
        ],
      },
    };
    setup();
    const user = userEvent.setup();
    const nav = await screen.findByRole("navigation", {
      name: "Bereiche im Kursraum",
    });
    await user.click(within(nav).getByRole("link", { name: "Kursinhalte" }));
    expect(
      await screen.findByRole("button", { name: "Modul hinzufügen" }),
    ).toBeVisible();
    await user.click(
      screen.getByRole("button", { name: "Teilnehmendenvorschau" }),
    );
    expect(await screen.findByText("Published module")).toBeVisible();
  });

  it("defers hidden course panels and only opens full timed exam state when needed", async () => {
    fake.workspace.access.manager = true;
    fake.workspace.exams = {
      required: false,
      version: 0,
      can_edit: true,
      documents: [],
    };
    fake.workspace.sessions = [
      {
        id: "session-a",
        starts_at: "2026-03-10T09:00:00Z",
        ends_at: "2026-03-10T10:00:00Z",
        attendance: null,
        minutes: null,
        version: 0,
        can_check_in: false,
        can_verify: false,
      },
    ];
    setup("#course-overview");
    const navigation = await screen.findByRole("navigation", {
      name: "Bereiche im Kursraum",
    });
    await waitFor(() =>
      expect(fake.rpc).toHaveBeenCalledWith("course_exam_state", {
        p_run_id: "course-a",
        p_projection: "navigation",
      }),
    );
    expect(fake.rpc).not.toHaveBeenCalledWith("course_exam_state", {
      p_run_id: "course-a",
    });
    expect(
      fake.rpc.mock.calls.some(([name]) =>
        [
          "course_session_register",
          "training_delivery_view",
          "course_content_studio",
        ].includes(name),
      ),
    ).toBe(false);
    const link = navigation.querySelector<HTMLAnchorElement>(
      'a[href$="#course-exam"]',
    );
    expect(link).toBeVisible();
    await userEvent.click(link!);
    await waitFor(() =>
      expect(fake.rpc).toHaveBeenCalledWith("course_exam_state", {
        p_run_id: "course-a",
      }),
    );
    expect(link).toHaveAttribute("aria-current", "location");
  });

  it("offers both native exam formats when an authorised CMS manager opens a new course", async () => {
    fake.workspace.access.manager = true;
    fake.workspace.exams = {
      required: false,
      version: 0,
      can_edit: true,
      documents: [],
    };
    setup("#course-exam");
    const user = userEvent.setup();
    expect(
      await screen.findByRole("heading", { name: "Klausuren" }),
    ).toBeVisible();
    await waitFor(() =>
      expect(fake.rpc).toHaveBeenCalledWith("course_exam_state", {
        p_run_id: "course-a",
      }),
    );
    const courseExam = document.getElementById("course-exam")!;
    await user.click(
      within(courseExam).getByText("PDF-Klausur", { exact: true }),
    );
    expect(
      within(courseExam).getByRole("textbox", { name: "Klausurname" }),
    ).toHaveValue("");
    await user.click(
      within(courseExam).getByText("Freitextprüfung", { exact: true }),
    );
    expect(
      await within(courseExam).findByRole("textbox", { name: "Prüfungstitel" }),
    ).toHaveValue("");
    expect(within(courseExam).queryByText(/SCORM|H5P/)).not.toBeInTheDocument();
  });

  it("gives a confirmed lecturer exam setup and a separate marking workspace", async () => {
    fake.workspace.exams = {
      required: false,
      version: 0,
      can_edit: true,
      documents: [],
    };
    const user = userEvent.setup();
    setup("#course-exam");
    const section = await screen.findByRole("heading", { name: "Klausuren" });
    const creation = section.closest("#course-exam") as HTMLElement;
    expect(creation).toBeVisible();
    await user.click(
      within(creation).getByText("Freitextprüfung", { exact: true }),
    );
    expect(
      await within(creation).findByRole("textbox", { name: "Prüfungstitel" }),
    ).toBeVisible();
    expect(
      within(creation).queryByLabelText("Abgabe zur Bewertung auswählen"),
    ).not.toBeInTheDocument();

    const nav = screen.getByRole("navigation", {
      name: "Bereiche im Kursraum",
    });
    await user.click(
      within(nav).getByRole("link", { name: "Klausuren korrigieren" }),
    );
    const grading = (
      await screen.findByRole("heading", { name: "Klausuren korrigieren" })
    ).closest("#course-exam-results") as HTMLElement;
    await waitFor(() => expect(grading).toHaveFocus());
    expect(
      within(grading).queryByRole("textbox", { name: "Prüfungstitel" }),
    ).not.toBeInTheDocument();
    expect(creation).toHaveClass("course-room-section-inactive");
  });

  it("opens the latest published exam in marking when the author has a newer draft", async () => {
    const version = (
      revision: number,
      title: string,
      published_at: string | null,
    ) => ({
      revision,
      title,
      published_at,
      opens_at: "2026-03-10T09:00:00Z",
      closes_at: "2026-03-10T10:00:00Z",
      deadline: "2026-03-10T10:00:00Z",
      pass_percent: 50,
      questions: [{ prompt: "Explain the fictional exercise", max_points: 10 }],
    });
    const draft = version(2, "Unpublished replacement", null);
    const published = version(1, "Published original", "2026-03-10T08:00:00Z");
    const state = {
      ...(fake.learningReads.course_text_exam as object),
      head_revision: 2,
      versions: [draft, published].map(({ revision, title, published_at }) => ({
        revision,
        title,
        published_at,
      })),
    };
    const otherwise = fake.rpc.getMockImplementation()!;
    fake.rpc.mockImplementation(
      (name: string, args?: { p_revision?: number }) =>
        name === "course_text_exam"
          ? {
              abortSignal: async () => ({
                data: {
                  ...state,
                  exam: args?.p_revision === 1 ? published : draft,
                },
                error: null,
              }),
            }
          : otherwise(name, args),
    );
    setup("#course-exam-results");
    expect(
      await screen.findByRole(
        "heading",
        { name: "Published original" },
        { timeout: 5000 },
      ),
    ).toBeVisible();
    expect(
      screen.queryByRole("heading", { name: "Unpublished replacement" }),
    ).toBeNull();
    expect(fake.rpc).toHaveBeenCalledWith(
      "course_text_exam",
      expect.objectContaining({ p_run_id: "course-a", p_revision: 1 }),
    );
  });

  it("opens an exact course class-log tab and reads only that run", async () => {
    fake.workspace.sessions = [
      {
        id: "session-a",
        starts_at: "2026-03-10T09:00:00Z",
        ends_at: "2026-03-10T10:00:00Z",
        attendance: null,
        minutes: null,
        version: 0,
        can_check_in: false,
        can_verify: false,
      },
    ];
    fake.learningReads.course_lesson_log_list = { items: [], has_more: false };
    setup("#course-lesson-log");
    const heading = await screen.findByRole("heading", { name: "Klassenbuch" });
    expect(heading.closest("#course-lesson-log")).toBeVisible();
    await waitFor(() =>
      expect(fake.rpc).toHaveBeenCalledWith("course_lesson_log_list", {
        p_scope: "own",
        p_before_at: null,
        p_before_id: null,
        p_limit: 25,
        p_course_run_id: "course-a",
      }),
    );
  });

  it("explains a company exam bookmark with no available exam without offering exam controls", async () => {
    fake.workspace.access = {
      manager: false,
      teacher: false,
      learner: false,
      client: true,
      staff: false,
      lms_enabled: true,
    };
    fake.workspace.exams = {
      required: false,
      version: null,
      can_edit: false,
      documents: [],
    };
    fake.learningReads.course_exam_state = null;
    setup("#course-exam");
    const message = await screen.findByText(
      "Für diesen Kurs ist derzeit keine Klausur verfügbar.",
    );
    const area = message.closest<HTMLElement>("#course-exam")!;
    expect(area).toBeVisible();
    await waitFor(() => expect(area).toHaveFocus());
    const nav = screen.getByRole("navigation", {
      name: "Bereiche im Kursraum",
    });
    expect(nav.querySelector('[href$="#course-exam"]')).toBeNull();
    expect(
      within(nav).getByRole("link", { name: "Materialien" }),
    ).toBeVisible();
    await userEvent.click(
      within(area).getByRole("link", { name: "Kursübersicht" }),
    );
    expect(area).not.toBeInTheDocument();
    await waitFor(() =>
      expect(document.getElementById("course-overview")).toHaveFocus(),
    );
  });

  it("names the company view Exam results and keeps the separate evaluation anchor unique", async () => {
    fake.workspace.access = {
      manager: false,
      teacher: false,
      learner: false,
      client: true,
      staff: false,
      lms_enabled: true,
    };
    fake.workspace.exams = {
      required: true,
      version: 1,
      can_edit: true,
      documents: [],
    };
    const stamp = "2026-03-10T10:00:00Z";
    const released = {
      title: "Fictional published exam",
      visible_from: stamp,
      starts_at: stamp,
      ends_at: stamp,
      pass_percent: 60,
      version: 1,
      required: true,
      published: true,
      open: false,
      grading_open: true,
      can_submit: false,
      can_grade: false,
      submitted_at: null,
      draft: null,
      rows: [],
    };
    fake.learningReads.course_exam_state = {
      ...released,
      published: false,
      rows: [
        {
          participant_id: "cccccccc-1234-4789-a000-000000000001",
          name: "Fictional unpublished roster entry",
          submitted_at: stamp,
          version_id: null,
          file_name: null,
          score: 75,
        },
      ],
    };
    fake.learningReads.course_evaluations = {
      completed: true,
      writable: true,
      targets: [],
      summaries: [],
      mine: [],
    };
    const client = setup("#course-exam-results");
    const nav = await screen.findByRole("navigation", {
      name: "Bereiche im Kursraum",
    });
    const results = await within(nav).findByRole("link", {
      name: "Klausurergebnisse",
    });
    expect(results).toHaveAttribute("aria-current", "location");
    expect(
      await screen.findByText(/noch keine Klausurergebnisse freigegeben/),
    ).toBeVisible();
    const targetSection = document.getElementById("course-exam-results");
    await waitFor(() => expect(targetSection).toHaveFocus());
    expect(screen.queryByText("Fictional unpublished roster entry")).toBeNull();
    fake.learningReads.course_exam_state = released;
    await act(async () => {
      await client.invalidateQueries({ queryKey: ["timed-exam"] });
    });
    await waitFor(() =>
      expect(
        screen.queryByText(/noch keine Klausurergebnisse freigegeben/),
      ).toBeNull(),
    );
    expect(targetSection).toHaveFocus();
    expect(
      within(nav).queryByRole("link", { name: "Klausuren korrigieren" }),
    ).toBeNull();
    await userEvent.click(
      within(nav).getByRole("link", { name: "Kursbewertungen" }),
    );
    const target = document.querySelectorAll("#course-evaluations");
    expect(target).toHaveLength(1);
    await waitFor(() => expect(target[0]).toHaveFocus());
  });

  it("opens a learner's published text exam without authoring or PDF controls", async () => {
    fake.workspace.access = {
      manager: false,
      teacher: false,
      learner: true,
      client: false,
      staff: false,
      lms_enabled: true,
    };
    const published = {
      revision: 1,
      title: "Published text exam",
      published_at: "2026-03-10T08:00:00Z",
    };
    fake.learningReads.course_text_exam = {
      ...(fake.learningReads.course_text_exam as object),
      staff: false,
      can_author: false,
      head_revision: null,
      versions: [published],
      exam: {
        ...published,
        opens_at: "2026-03-10T09:00:00Z",
        closes_at: "2026-03-10T11:00:00Z",
        deadline: "2026-03-10T11:00:00Z",
        pass_percent: 50,
        questions: [{ prompt: "Explain a fictional process", max_points: 10 }],
      },
    };
    setup("#course-learning");
    const user = userEvent.setup();
    await user.click(
      await screen.findByRole("link", { name: "Zu den Klausuren" }),
    );
    await userEvent.click(
      await screen.findByText("Freitextprüfung", { exact: true }),
    );
    expect(
      await screen.findByRole("heading", { name: "Published text exam" }),
    ).toBeVisible();
    expect(fake.rpc).toHaveBeenCalledWith(
      "course_text_exam",
      expect.objectContaining({ p_revision: null }),
    );
    expect(
      screen.queryByText("PDF-Klausur", { exact: true }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("textbox", { name: "Prüfungstitel" }),
    ).not.toBeInTheDocument();
  });

  it("loads the learner workspace once on attendance and refreshes it for observed exam changes", async () => {
    fake.workspace.access = {
      manager: false,
      teacher: false,
      staff: false,
      client: false,
      learner: true,
      lms_enabled: true,
    };
    fake.workspace.sessions = [
      {
        id: "session-a",
        starts_at: "2026-03-10T09:00:00Z",
        ends_at: "2026-03-10T10:00:00Z",
        attendance: null,
        minutes: null,
        version: 0,
        can_check_in: false,
        can_verify: false,
      },
    ];
    const client = setup("#course-register");
    const count = (rpc: string) =>
      fake.rpc.mock.calls.filter(([name]) => name === rpc).length;
    expect(
      await screen.findByRole("heading", { name: "Meine Anwesenheit" }),
    ).toBeVisible();
    expect(count("course_exam_state")).toBe(0);
    expect(count("course_workspace")).toBe(1);

    // Opening exams discovers a known empty schedule for the first time.
    const navigation = screen.getByRole("navigation", {
      name: "Bereiche im Kursraum",
    });
    const examLink = navigation.querySelector<HTMLAnchorElement>(
      'a[href$="#course-exam"]',
    )!;
    await userEvent.click(examLink);
    await waitFor(() => expect(count("course_workspace")).toBe(2));
    const key = ["timed-exam", "learner-a", "course-a"];
    const refreshExam = async (value: unknown) => {
      fake.learningReads.course_exam_state = value;
      await act(async () => {
        await client.invalidateQueries({ queryKey: key });
      });
    };
    const stamp = "2026-03-10T09:00:00Z";
    const exam = {
      title: "PDF exam",
      visible_from: stamp,
      starts_at: stamp,
      ends_at: stamp,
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
    await refreshExam(exam);
    await waitFor(() => expect(count("course_workspace")).toBe(3));
    await refreshExam({ ...exam, open: false });
    await waitFor(() => expect(count("course_workspace")).toBe(4));
    await refreshExam({ ...exam, open: false });
    expect(count("course_workspace")).toBe(4);
    await refreshExam({ invalid: true });
    await waitFor(() => expect(count("course_workspace")).toBe(5));
    await refreshExam(null);
    await waitFor(() => expect(count("course_workspace")).toBe(6));
  });

  it("opens the current timed exam before the course overview has refreshed", async () => {
    fake.workspace.access = {
      ...fake.workspace.access,
      staff: false,
      teacher: false,
      learner: true,
    };
    const title = "Fictional PDF exam";
    fake.learningReads.course_exam_state = {
      title,
      visible_from: "2026-03-10T08:00:00Z",
      starts_at: "2026-03-10T09:00:00Z",
      ends_at: "2026-03-10T11:00:00Z",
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
    setup("#course-exam");
    expect(await screen.findByRole("heading", { name: title })).toBeVisible();
    expect(
      screen.getByRole("button", { name: /^PDF-Klausur/ }),
    ).toHaveAttribute("aria-expanded", "true");
  });

  it("connects learner quiz, feedback and completion without staff controls", async () => {
    fake.workspace.access = {
      manager: false,
      learner: true,
      teacher: false,
      client: false,
      staff: false,
      lms_enabled: true,
    };
    fake.workspace.quiz = {
      version: 4,
      published: true,
      attempts: 0,
      max_attempts: 2,
      pass_percent: 75,
      questions: [{ prompt: "Fictional quiz?", options: ["Yes", "No"] }],
      last_score: null,
      passed: false,
    };
    const user = userEvent.setup();
    setup();
    expect(
      await screen.findByRole("heading", { name: "Mini-Quiz" }),
    ).toBeVisible();
    expect(screen.getByRole("link", { name: "LMS-Kurse" })).toHaveAttribute(
      "href",
      "/lms",
    );
    expect(
      screen.queryByRole("link", { name: "Kurs verwalten" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Neue Quizfassung speichern" }),
    ).not.toBeInTheDocument();
    const feedback = screen.getByText("Kursfeedback & Qualität", {
      exact: true,
    });
    expect(feedback.closest("details")).not.toHaveAttribute("open");
    await user.click(feedback);
    expect(
      screen.getByRole("button", { name: "Kursfeedback speichern" }),
    ).toBeVisible();
    expect(
      screen.getByRole("heading", { name: "Mein Abschlussdokument" }),
    ).toBeVisible();
    await user.click(screen.getByRole("radio", { name: "Yes" }));
    expect(await screen.findByText("Antwortentwurf gespeichert")).toBeVisible();
    expect(fake.rpc).toHaveBeenCalledWith(
      "save_course_quiz_draft",
      expect.objectContaining({
        p_quiz_version: 4,
        p_attempt_number: 1,
        p_expected_revision: 0,
        p_answers: [0],
      }),
    );

    await user.click(
      screen.getByRole("button", { name: "Antworten verbindlich abgeben" }),
    );
    await waitFor(() =>
      expect(fake.rpc).toHaveBeenCalledWith(
        "course_workspace_action",
        expect.objectContaining({
          p_action: "quiz_attempt",
          p_expected_version: 4,
          p_payload: expect.objectContaining({ answers: [0] }),
        }),
      ),
    );
  });

  it.each([false, true])(
    "loads only the exact company course's scoped preparation (Premium: %s)",
    async (premium) => {
      fake.workspace.ended = false;
      fake.workspace.lms_enabled = premium;
      fake.workspace.access = {
        manager: false,
        teacher: false,
        learner: false,
        client: true,
        staff: false,
        lms_enabled: premium,
      };
      fake.workspace.sessions = [
        {
          id: "s1",
          starts_at: "2026-03-10T09:00:00Z",
          ends_at: "2026-03-10T10:00:00Z",
          attendance: null,
          minutes: null,
          version: 0,
          can_check_in: false,
          can_verify: false,
        },
      ];
      setup("#course-overview");
      const nav = await screen.findByRole("navigation", {
        name: "Bereiche im Kursraum",
      });
      expect(
        fake.rpc.mock.calls.some(([name]) => name === "course_readiness"),
      ).toBe(false);
      const desktop = within(
        nav.querySelector<HTMLElement>(".course-room-desktop-navigation")!,
      );
      const teaching = within(
        desktop.getByRole("group", { name: "Kurs & Unterricht" }),
      );
      expect(
        teaching.getByRole("link", { name: "Klassenbuch" }),
      ).toHaveAttribute(
        "href",
        "/courses/course-a/workspace#course-lesson-log",
      );
      expect(
        teaching.getByRole("link", { name: "Anwesenheit" }),
      ).toHaveAttribute("href", "/courses/course-a/workspace#course-register");
      const organisation = desktop.getByRole("group", {
        name: "Kursorganisation",
      });
      expect(
        within(organisation).getByRole("link", { name: "Teilnehmende" }),
      ).toBeVisible();
      await userEvent.click(
        within(organisation).getByRole("link", { name: "Kursbereitschaft" }),
      );
      await waitFor(
        () =>
          expect(fake.rpc).toHaveBeenCalledWith("course_readiness", {
            p_course_run_id: fake.workspace.id,
          }),
        { timeout: 5000 },
      );
    },
  );

  it("shows operational course details without retired learner and delivery workflows", async () => {
    setup();
    expect(
      await screen.findByRole("heading", { name: "Kursübersicht" }),
    ).toBeVisible();
    expect(
      screen.getByRole("link", { name: "Kurs verwalten" }),
    ).toHaveAttribute("href", "/courses?run=course-a");
    expect(
      screen.queryByRole("link", { name: "Kursbereitschaft" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByLabelText("Persönliche Kursnotizen"),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Kursteilnahme stornieren" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Anwesenheit bestätigen" }),
    ).not.toBeInTheDocument();
  });

  it("reports that no existing version can be shared after opening the picker", async () => {
    fake.workspace.access.manager = true;
    setup("#course-materials");
    expect(
      await screen.findByRole("heading", { name: "Neue Kursdatei freigeben" }),
    ).toBeVisible();
    expect(fake.rpc).not.toHaveBeenCalledWith("course_workspace", {
      p_run_id: "course-a",
      p_projection: "browser",
    });
    await userEvent.click(
      screen.getByText("Vorhandene Dateifassung freigeben"),
    );
    expect(
      await screen.findByText(
        "Keine freigabefähigen Dateifassungen vorhanden.",
      ),
    ).toBeVisible();
  });

  it("shares an authorized file version with operational audiences only", async () => {
    fake.workspace.access.manager = true;
    const reviewedVersion = "0a266e55-1719-43a8-87d7-322386a4817e";
    fake.learningReads.reviewed_options = [
      { id: reviewedVersion, name: "Course notes", version: 2 },
    ];
    const user = userEvent.setup();
    setup("#course-materials");
    await user.click(
      await screen.findByText("Vorhandene Dateifassung freigeben"),
    );
    const versions = await screen.findByRole("combobox", {
      name: "Geprüfte Dateifassung",
    });
    await user.selectOptions(versions, reviewedVersion);
    const audience = document.getElementById(
      "resource-audience",
    ) as HTMLSelectElement;
    expect(
      audience.querySelector('option[value="participants"]'),
    ).not.toBeNull();
    await user.selectOptions(audience, "staff");
    await user.click(screen.getByRole("button", { name: "Fassung freigeben" }));
    await waitFor(() =>
      expect(fake.rpc).toHaveBeenCalledWith(
        "course_workspace_action",
        expect.objectContaining({
          p_action: "resource_share",
          p_payload: expect.objectContaining({
            version_id: reviewedVersion,
            audience: "staff",
          }),
        }),
      ),
    );
  });
  it("uploads a clean lecturer file and shares exactly its returned version", async () => {
    fake.upload.mockImplementation(async () => {
      fake.signingToken = token(nativeSession, "refreshed");
      return { status: "clean", current_version_id: "new-clean-version" };
    });
    const user = userEvent.setup();
    setup();
    await user.upload(
      await screen.findByLabelText("Datei auswählen"),
      new File(["fictional PDF bytes"], "Fictional-course.pdf", {
        type: "application/pdf",
      }),
    );
    expect(
      (screen.getByLabelText("Datei auswählen") as HTMLInputElement).files,
    ).toHaveLength(1);
    expect(
      screen.getByRole("button", { name: "Datei prüfen und freigeben" }),
    ).toBeEnabled();
    await user.selectOptions(
      document.getElementById("upload-resource-audience") as HTMLSelectElement,
      "participants",
    );
    fireEvent.submit(
      (screen.getByLabelText("Datei auswählen") as HTMLInputElement).form!,
    );
    await waitFor(() =>
      expect(fake.upload).toHaveBeenCalledWith(
        expect.objectContaining({ name: "Fictional-course.pdf" }),
        {
          scope: "personal",
          kind: "material",
          clientId: expect.any(String),
          expectedActor: "learner-a",
          expectedSession: expect.objectContaining({
            access_token: token(nativeSession, "initial"),
          }),
        },
        expect.any(Function),
      ),
    );
    await waitFor(() =>
      expect(fake.rpc).toHaveBeenCalledWith(
        "course_workspace_action",
        expect.objectContaining({
          p_action: "resource_share",
          p_payload: {
            version_id: "new-clean-version",
            audience: "participants",
            category: "material",
          },
        }),
      ),
    );
    expect(fake.rpcHeader).toHaveBeenCalledWith(
      "course_workspace_action",
      "Authorization",
      `Bearer ${token(nativeSession, "refreshed")}`,
    );
  });
  it("rejects an empty course file before upload", async () => {
    const user = userEvent.setup();
    setup("#course-materials");
    const file = await screen.findByLabelText("Datei auswählen");
    await user.upload(
      file,
      new File([], "empty.pdf", { type: "application/pdf" }),
    );
    expect(file).toHaveAttribute("aria-invalid", "true");
    expect(
      screen.getByText("Wähle eine Datei mit Inhalt und höchstens 10 MiB."),
    ).toBeVisible();
    expect(
      screen.getByRole("button", { name: "Datei prüfen und freigeben" }),
    ).toBeDisabled();
    expect(fake.upload).not.toHaveBeenCalled();
  });

  it.each(["account", "native session"] as const)(
    "does not publish an uploaded version when the %s changes",
    async (boundary) => {
      fake.upload.mockImplementation(async () => {
        if (boundary === "account") fake.signingActor = "other-actor";
        else fake.signingToken = token(replacementSession, "new-login");
        return { status: "clean", current_version_id: "new-clean-version" };
      });
      const user = userEvent.setup();
      setup("#course-materials");
      const input = (await screen.findByLabelText(
        "Datei auswählen",
      )) as HTMLInputElement;
      await user.upload(
        input,
        new File(["Fictional PDF"], "review.pdf", { type: "application/pdf" }),
      );
      fireEvent.submit(input.form!);
      expect(
        await screen.findByText(/Das angemeldete Konto hat gewechselt/),
      ).toBeVisible();
      expect(fake.rpc).not.toHaveBeenCalledWith(
        "course_workspace_action",
        expect.objectContaining({ p_action: "resource_share" }),
      );
    },
  );

  it("requires a real resource receipt before showing a successful course share", async () => {
    fake.upload.mockResolvedValue({
      status: "clean",
      current_version_id: "checked-file-version",
    });
    fake.pending = Promise.resolve({ id: null, saved: true });
    setup("#course-materials");
    const input = (await screen.findByLabelText(
      "Datei auswählen",
    )) as HTMLInputElement;
    await userEvent.upload(
      input,
      new File(["Fictional PDF"], "review.pdf", { type: "application/pdf" }),
    );
    fireEvent.submit(input.form!);
    expect(await screen.findByText(/Dateiprüfung ist bestätigt/)).toBeVisible();
    expect(
      screen.queryByText("Geprüfte Dateifassung für den Kurs freigegeben."),
    ).toBeNull();
    fake.pending = Promise.resolve({ id: "confirmed-resource", saved: true });
    fireEvent.submit(input.form!);
    expect(
      await screen.findByText(
        "Geprüfte Dateifassung für den Kurs freigegeben.",
      ),
    ).toBeVisible();
    expect(fake.upload).toHaveBeenCalledTimes(1);
  });

  it("retries an unconfirmed lecturer share with the same audience and checked version", async () => {
    fake.upload.mockResolvedValue({
      status: "clean",
      current_version_id: "new-clean-version",
    });
    fake.shareError = new Error("connection interrupted");
    const user = userEvent.setup();
    setup();
    const fileInput = (await screen.findByLabelText(
      "Datei auswählen",
    )) as HTMLInputElement;
    const audience = document.getElementById(
      "upload-resource-audience",
    ) as HTMLSelectElement;
    await user.upload(
      fileInput,
      new File(["fictional contents"], "Handout.pdf", {
        type: "application/pdf",
      }),
    );
    await user.selectOptions(audience, "participants");
    fireEvent.submit(fileInput.form!);
    expect(await screen.findByText(/Dateiprüfung ist bestätigt/)).toBeVisible();
    expect(audience).toBeDisabled();

    fake.shareError = null;
    expect(
      screen.getByRole("button", { name: "Freigabe erneut versuchen" }),
    ).toBeEnabled();
    fireEvent.submit(fileInput.form!);
    expect(
      await screen.findByText(
        "Geprüfte Dateifassung für den Kurs freigegeben.",
      ),
    ).toBeVisible();
    expect(fake.upload).toHaveBeenCalledTimes(1);
    const shares = fake.rpc.mock.calls.filter(
      ([name, args]) =>
        name === "course_workspace_action" &&
        args.p_action === "resource_share",
    );
    expect(shares).toHaveLength(2);
    expect(shares[0][1]).toEqual(shares[1][1]);
    expect(shares[1][1].p_payload).toEqual({
      version_id: "new-clean-version",
      audience: "participants",
      category: "material",
    });
  });
  it("does not offer removal of a company-owned course file to a lecturer", async () => {
    fake.workspace.resources = [
      {
        id: "company-file",
        name: "Fictional company handout",
        version_id: "clean-version",
        version: 1,
        sha256: "a".repeat(64),
        category: "material",
        audience: "all",
        acknowledged: false,
        ownership_kind: "company",
        can_remove: false,
      },
    ];
    setup();
    expect(await screen.findByText("Fictional company handout")).toBeVisible();
    expect(
      screen.queryByRole("button", { name: "Aus Kurs entfernen" }),
    ).not.toBeInTheDocument();
  });
  it("lets a company remove its restricted share without offering the file bytes", async () => {
    fake.workspace.access.teacher = false;
    fake.workspace.access.staff = false;
    fake.workspace.access.client = true;
    fake.workspace.resources = [
      {
        id: "restricted-share",
        name: "Fictional participant handout",
        version_id: null,
        version: 1,
        sha256: null,
        category: "material",
        audience: "participants",
        acknowledged: false,
        ownership_kind: "company",
        can_remove: true,
        can_download: false,
      },
    ];
    setup("#course-materials");
    const files = await screen.findByRole("region", { name: "Kursdateien" });
    expect(
      within(files).getByText("Fictional participant handout"),
    ).toBeVisible();
    expect(
      within(files).getByRole("button", { name: "Aus Kurs entfernen" }),
    ).toBeVisible();
    expect(
      within(files).queryByRole("button", { name: "Herunterladen" }),
    ).not.toBeInTheDocument();
    expect(
      within(files).queryByRole("button", { name: "Empfang bestätigen" }),
    ).not.toBeInTheDocument();
  });
  it("shows enrolled participants the download without course file management actions", async () => {
    fake.workspace.access.teacher = false;
    fake.workspace.access.staff = false;
    fake.workspace.access.learner = true;
    fake.workspace.resources = [
      {
        id: "participant-share",
        name: "Fictional published handout",
        version_id: "clean-version",
        version: 1,
        sha256: "a".repeat(64),
        category: "material",
        audience: "all",
        acknowledged: false,
        ownership_kind: "company",
        can_remove: false,
      },
    ];
    setup("#course-materials");
    const files = await screen.findByRole("region", { name: "Kursdateien" });
    expect(
      within(files).getByRole("button", { name: "Herunterladen" }),
    ).toBeVisible();
    expect(
      within(files).queryByRole("button", { name: "Aus Kurs entfernen" }),
    ).not.toBeInTheDocument();
    expect(
      within(files).queryByRole("button", { name: "Empfang bestätigen" }),
    ).not.toBeInTheDocument();
    expect(
      within(files).queryByLabelText("Datei auswählen"),
    ).not.toBeInTheDocument();
  });
  it("only withdraws the selected visible course file after confirmation", async () => {
    fake.workspace.resources = [
      {
        id: "visible-share",
        name: "Fictional teaching file",
        version_id: "clean-version",
        version: 1,
        sha256: "a".repeat(64),
        category: "material",
        audience: "all",
        acknowledged: false,
        ownership_kind: "lecturer",
        can_remove: true,
      },
    ];
    const user = userEvent.setup();
    setup();
    const remove = await screen.findByRole("button", {
      name: "Aus Kurs entfernen",
    });
    await user.click(remove);
    let dialog = within(
      screen.getByRole("dialog", { name: /Fictional teaching file/ }),
    );
    await user.click(dialog.getByRole("button", { name: "Abbrechen" }));
    expect(fake.rpc).not.toHaveBeenCalledWith(
      "course_workspace_action",
      expect.objectContaining({
        p_action: "resource_remove",
      }),
    );
    await user.click(remove);
    dialog = within(
      screen.getByRole("dialog", { name: /Fictional teaching file/ }),
    );
    await user.click(
      dialog.getByRole("button", { name: "Aus Kurs entfernen" }),
    );
    await waitFor(() =>
      expect(fake.rpc).toHaveBeenCalledWith(
        "course_workspace_action",
        expect.objectContaining({
          p_action: "resource_remove",
          p_payload: { id: "visible-share" },
        }),
      ),
    );
  });
  it("does not create a course share when file validation rejects an upload", async () => {
    fake.upload.mockRejectedValue(new Error("scan_rejected"));
    const user = userEvent.setup();
    setup();
    await user.upload(
      await screen.findByLabelText("Datei auswählen"),
      new File(["fictional contents"], "Rejected.pdf", {
        type: "application/pdf",
      }),
    );
    fireEvent.submit(
      (screen.getByLabelText("Datei auswählen") as HTMLInputElement).form!,
    );
    expect(
      await screen.findByText(
        /Format- und Inhaltsprüfung wurde nicht bestätigt/,
      ),
    ).toBeVisible();
    expect(
      fake.rpc.mock.calls.some(
        ([name, args]) =>
          name === "course_workspace_action" &&
          args.p_action === "resource_share",
      ),
    ).toBe(false);
  });
  it.each([false, true])(
    "opens the learner's own attendance at #course-register (Premium %s)",
    async (premium) => {
      fake.workspace.lms_enabled = premium;
      fake.workspace.access = {
        manager: false,
        teacher: false,
        staff: false,
        client: false,
        learner: true,
        lms_enabled: premium,
      };
      fake.workspace.sessions = [
        {
          id: "s1",
          starts_at: "2026-03-10T09:00:00Z",
          ends_at: "2026-03-10T10:00:00Z",
          attendance: "absent",
          personal_register_status: "excused",
          minutes: 0,
          version: 1,
          can_check_in: false,
          can_verify: false,
        },
        {
          id: "s2",
          starts_at: "2026-03-11T09:00:00Z",
          ends_at: "2026-03-11T10:00:00Z",
          attendance: "attended",
          minutes: 45,
          version: 1,
          can_check_in: false,
          can_verify: false,
        },
      ];
      setup();
      const attendanceLink = await screen.findByRole("link", {
        name: "Meine Anwesenheit",
      });
      expect(attendanceLink).toHaveAttribute(
        "href",
        "/courses/course-a/workspace#course-register",
      );
      await userEvent.click(attendanceLink);
      expect(attendanceLink).toHaveAttribute("aria-current", "location");
      const panel = (
        await screen.findByRole("heading", { name: "Meine Anwesenheit" })
      ).closest("section")!;
      expect(within(panel).getByText(/Entschuldigt/)).toBeVisible();
      expect(within(panel).getByText(/45 Minuten/)).toBeVisible();
      expect(within(panel).queryByRole("button")).toBeNull();
      expect(
        fake.rpc.mock.calls.some(
          ([name]) => name === "course_session_register",
        ),
      ).toBe(false);
    },
  );

  it.each([true, false])(
    "requires a confirmed receipt for a learner attendance report (%s)",
    async (saved) => {
      fake.workspace.access = {
        manager: false,
        teacher: false,
        staff: false,
        client: false,
        learner: true,
        lms_enabled: true,
      };
      fake.workspace.sessions = [
        {
          id: "s1",
          starts_at: "2026-03-10T09:00:00Z",
          ends_at: "2026-03-10T10:00:00Z",
          attendance: null,
          minutes: null,
          version: 0,
          can_check_in: true,
          can_verify: false,
        },
      ];
      const originalRpc = fake.rpc.getMockImplementation()!;
      fake.rpc.mockImplementation((name, args) => {
        if (
          name !== "course_workspace_action" ||
          args.p_action !== "attendance_report"
        )
          return originalRpc(name, args);
        if (saved) {
          fake.workspace.sessions = fake.workspace.sessions.map((session) => ({
            ...session,
            attendance: "reported",
            can_check_in: false,
          }));
        }
        return Promise.resolve({ data: { id: null, saved }, error: null });
      });
      setup("#course-register");
      await userEvent.click(
        await screen.findByRole("button", {
          name: /^Meine Anwesenheit melden/,
        }),
      );
      expect(fake.rpc).toHaveBeenCalledWith("course_workspace_action", {
        p_run_id: "course-a",
        p_action: "attendance_report",
        p_payload: { session_id: "s1" },
        p_expected_version: 0,
      });
      if (saved) {
        expect(
          await screen.findByText(/Deine Meldung wurde gespeichert/),
        ).toBeVisible();
        expect(
          screen.queryByRole("button", { name: /^Meine Anwesenheit melden/ }),
        ).toBeNull();
      } else {
        expect(
          await screen.findByText(/Die Meldung konnte nicht bestätigt werden/),
        ).toBeVisible();
        expect(
          screen.queryByText(/Deine Meldung wurde gespeichert/),
        ).toBeNull();
      }
    },
  );

  it("renders course facts and sessions while hiding retained Premium data", async () => {
    fake.workspace.lms_enabled = false;
    fake.workspace.access.lms_enabled = false;
    fake.workspace.resources = [
      {
        id: "retained-resource",
        name: "Fictional published material",
        version_id: "retained-version",
        version: 1,
        sha256: "a".repeat(64),
        category: "material",
        audience: "all",
        acknowledged: false,
      },
    ] as CourseWorkspace["resources"];
    fake.workspace.preparation = [
      {
        id: "retained-preparation",
        label: "Fictional retained checklist",
        done: false,
        client_visible: false,
        version: 1,
      },
    ] as CourseWorkspace["preparation"];
    fake.workspace.roster = [
      {
        user_id: "fictional-participant",
        name: "Fictional participant",
        status: "enrolled",
        completion_id: null,
        sessions: [],
      },
    ];
    setup();
    expect(
      await screen.findByRole("heading", { name: "Fictional course" }),
    ).toBeVisible();
    expect(
      screen.queryByRole("button", { name: "Modul hinzufügen" }),
    ).toBeNull();
    expect(screen.queryByText("SCORM-Kursinhalte")).toBeNull();
    expect(screen.getByText("Shared safe description")).toBeVisible();
    expect(screen.getByText("Linux practice")).toBeVisible();
    expect(screen.getByText("Fictional published material")).not.toBeVisible();
    await userEvent.click(screen.getByRole("link", { name: "Materialien" }));
    expect(screen.getByText("Fictional published material")).toBeVisible();
    expect(
      screen.queryByText("Fictional retained checklist"),
    ).not.toBeInTheDocument();
    expect(screen.queryByText("Fictional participant")).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Fassung freigeben" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Antwort speichern" }),
    ).not.toBeInTheDocument();
  });
  it("copies only the authorized validated teaching link after clipboard confirmation, and explains failure", async () => {
    const user = userEvent.setup();
    const writeText = vi
      .fn()
      .mockResolvedValueOnce(undefined)
      .mockRejectedValueOnce(new Error("denied"));
    vi.spyOn(navigator.clipboard, "writeText").mockImplementation(writeText);
    setup();
    await user.click(
      await screen.findByRole("button", { name: "Unterrichtslink kopieren" }),
    );
    expect(writeText).toHaveBeenCalledWith("https://example.invalid/class");
    expect(await screen.findByRole("status")).toHaveTextContent(
      "Unterrichtslink kopiert.",
    );
    await user.click(
      screen.getByRole("button", { name: "Unterrichtslink kopieren" }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent("manuell");
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
  });
  it("offers English copy controls only for valid HTTPS online courses", async () => {
    await i18n.changeLanguage("en");
    const user = userEvent.setup();
    const writeText = vi.fn().mockResolvedValue(undefined);
    vi.spyOn(navigator.clipboard, "writeText").mockImplementation(writeText);
    setup();
    await user.click(
      await screen.findByRole("button", { name: "Copy teaching link" }),
    );
    expect(await screen.findByRole("status")).toHaveTextContent(
      "Teaching link copied.",
    );
    expect(writeText).toHaveBeenCalledWith("https://example.invalid/class");
  });
  it("does not offer copying for an unsafe teaching URL", async () => {
    fake.workspace.venue = "javascript:alert(1)";
    setup();
    expect(await screen.findByText("Shared safe description")).toBeVisible();
    expect(
      screen.queryByRole("button", { name: "Unterrichtslink kopieren" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("link", { name: "Unterrichtslink öffnen" }),
    ).not.toBeInTheDocument();
  });
  it("does not offer a copy action for a physical course", async () => {
    fake.workspace.delivery_type = "onsite";
    setup();
    expect(await screen.findByText("Shared safe description")).toBeVisible();
    expect(
      screen.queryByRole("button", { name: "Unterrichtslink kopieren" }),
    ).not.toBeInTheDocument();
  });
  it("gives denied course links neutral recovery without exposing course facts or a retry", async () => {
    fake.error = { code: "42501" };
    setup();
    const heading = await screen.findByRole("heading", {
      name: "Diese Seite wurde nicht gefunden.",
    });
    expect(heading).toHaveFocus();
    expect(screen.getByRole("link", { name: "Zur Übersicht" })).toHaveAttribute(
      "href",
      "/",
    );
    expect(screen.queryByRole("button")).not.toBeInTheDocument();
    expect(screen.queryByText(fake.workspace.title)).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Unterrichtslink kopieren" }),
    ).not.toBeInTheDocument();
  });
  it("waits for committed shared preparation state and exposes read-only progress to a client", async () => {
    fake.workspace.access = {
      manager: false,
      teacher: true,
      learner: false,
      client: false,
      staff: true,
      lms_enabled: true,
    };
    fake.workspace.preparation = [
      {
        id: "task-a",
        label: "Lab accounts ready",
        done: false,
        client_visible: true,
        version: 1,
      },
    ];
    const user = userEvent.setup();
    setup();
    const checkbox = await screen.findByRole("checkbox", {
      name: "Lab accounts ready",
    });
    let resolve!: (value: unknown) => void;
    fake.pending = new Promise((r) => (resolve = r));
    await user.click(checkbox);
    expect(checkbox).not.toBeChecked();
    expect(checkbox).toBeDisabled();
    fake.workspace = {
      ...fake.workspace,
      preparation: [
        { ...fake.workspace.preparation[0], done: true, version: 2 },
      ],
    };
    await act(async () => resolve({ saved: true }));
    await waitFor(() => expect(checkbox).toBeChecked());
  });
  it("never renders retained private workspace data after a revoked read", async () => {
    const client = setup();
    expect(await screen.findByText("Shared safe description")).toBeVisible();
    fake.error = { code: "42501" };
    await act(async () => {
      await client.invalidateQueries({ queryKey: ["course-workspace"] });
    });
    await waitFor(() =>
      expect(
        screen.queryByLabelText("Persönliche Kursnotizen"),
      ).not.toBeInTheDocument(),
    );
    expect(
      screen.queryByText("Shared safe description"),
    ).not.toBeInTheDocument();
  });
});

it.each([
  ["teacher", "/lms"],
  ["client", "/lms"],
  ["learner", "/lms"],
] as const)(
  "links a standard course back to the right course list for %s",
  async (audience, target) => {
    fake.workspace.lms_enabled = false;
    fake.workspace.access = {
      manager: false,
      teacher: audience === "teacher",
      learner: audience === "learner",
      client: audience === "client",
      staff: audience === "teacher",
      lms_enabled: false,
    };
    setup();
    expect(
      await screen.findByRole("link", { name: "LMS-Kurse" }),
    ).toHaveAttribute("href", target);
  },
);

it("hides the loaded Premium workspace offline and rechecks it on reconnect", async () => {
  const connectivity = vi.spyOn(window.navigator, "onLine", "get");
  connectivity.mockReturnValue(true);
  try {
    setup();
    expect(await screen.findByText("Shared safe description")).toBeVisible();
    connectivity.mockReturnValue(false);
    act(() => window.dispatchEvent(new Event("offline")));
    expect(
      screen.queryByText("Shared safe description"),
    ).not.toBeInTheDocument();
    fake.error = new Error("company_premium_lms_off");
    let completeRead!: () => void;
    fake.workspaceRead = new Promise((resolve) => {
      completeRead = resolve;
    });
    connectivity.mockReturnValue(true);
    act(() => window.dispatchEvent(new Event("online")));
    expect(
      screen.queryByText("Shared safe description"),
    ).not.toBeInTheDocument();
    await act(async () => completeRead());
    expect(
      await screen.findByRole("heading", {
        name: "Lernarbeitsbereich deaktiviert",
      }),
    ).toBeVisible();
    expect(
      screen.queryByText("Shared safe description"),
    ).not.toBeInTheDocument();
  } finally {
    connectivity.mockRestore();
  }
});

it.each([false, true])(
  "holds the Academy curriculum draft offscreen until reconnect is authorized (revoked: %s)",
  async (revoked) => {
    const connectivity = vi.spyOn(window.navigator, "onLine", "get");
    connectivity.mockReturnValue(true);
    try {
      fake.workspace.lms_enabled = false;
      fake.workspace.access.lms_enabled = false;
      const client = setup("#course-curriculum", "active");
      fireEvent.click(
        await screen.findByRole("button", { name: "Modul hinzufügen" }),
      );
      const title = "Ungespeichertes fiktives Modul";
      fireEvent.change(screen.getByLabelText("Modultitel"), {
        target: { value: title },
      });
      expect(screen.getByRole("button", { name: title })).toBeVisible();

      connectivity.mockReturnValue(false);
      act(() => window.dispatchEvent(new Event("offline")));
      expect(screen.queryByText(title)).not.toBeInTheDocument();

      let completeRead!: () => void;
      fake.workspaceRead = new Promise((resolve) => {
        completeRead = resolve;
      });
      fake.error = revoked
        ? { code: "42501", message: "Course access denied" }
        : null;
      connectivity.mockReturnValue(true);
      act(() => window.dispatchEvent(new Event("online")));
      expect(screen.queryByText(title)).not.toBeInTheDocument();
      expect(
        fake.rpc.mock.calls.some(([name]) => name === "course_content_action"),
      ).toBe(false);
      await act(async () => completeRead());

      if (revoked) {
        await waitFor(() =>
          expect(
            client.getQueryState(["course-workspace", "learner-a", "course-a"])
              ?.status,
          ).toBe("error"),
        );
        expect(screen.queryByText(title)).not.toBeInTheDocument();
        fake.error = null;
        await act(async () =>
          client.invalidateQueries({ queryKey: ["course-workspace"] }),
        );
        await screen.findByRole("button", { name: "Modul hinzufügen" });
        expect(screen.queryByText(title)).not.toBeInTheDocument();
      } else {
        expect(
          await screen.findByRole("button", { name: title }),
        ).toBeVisible();
      }
    } finally {
      connectivity.mockRestore();
    }
  },
);

it.each([undefined, "active"] as const)(
  "keeps exam schedule input and focus across a background revision (%s)",
  async (academy) => {
    fake.workspace.exams = {
      required: true,
      version: 1,
      can_edit: true,
      documents: [],
    };
    const exam = {
      title: "Reviewed schedule",
      visible_from: "2030-10-25T09:00:31Z",
      starts_at: "2030-10-26T09:00:31Z",
      ends_at: "2030-10-26T11:00:31Z",
      pass_percent: 60,
      version: 1,
      required: true,
      published: false,
      open: false,
      grading_open: false,
      can_submit: false,
      can_grade: true,
      submitted_at: null,
      draft: null,
      rows: [],
    };
    fake.learningReads.course_exam_state = exam;
    const client = setup("#course-exam", academy);
    const user = userEvent.setup();
    const title = await screen.findByRole("textbox", { name: "Klausurname" });
    await user.clear(title);
    await user.type(title, "Fictional local draft");
    expect(title).toHaveValue("Fictional local draft");
    expect(title).toHaveFocus();
    fake.learningReads.course_exam_state = {
      ...exam,
      version: 2,
      title: "Another staff schedule",
    };
    await act(async () => {
      await client.invalidateQueries({ queryKey: ["timed-exam"] });
    });
    const reload = await screen.findByRole("button", {
      name: "Aktuellen Zeitplan laden",
    });
    expect(title).toHaveFocus();
    expect(title).toHaveValue("Fictional local draft");
    const save = screen.getByRole("button", { name: "Zeitfenster speichern" });
    expect(save).toBeDisabled();
    await user.click(reload);
    await waitFor(() => expect(title).toHaveValue("Another staff schedule"));
    expect(save).toBeEnabled();

    const respond = fake.rpc.getMockImplementation()!;
    fake.rpc.mockImplementation((name, args, options) => {
      if (name !== "save_course_exam_schedule")
        return respond(name, args, options);
      fake.learningReads.course_exam_state = {
        ...exam,
        version: 3,
        title: args?.p_title,
      };
      return Promise.resolve({ data: true, error: null });
    });
    await user.clear(title);
    await user.type(title, "Reviewed new schedule");
    await user.click(save);
    await waitFor(() =>
      expect(fake.rpc).toHaveBeenCalledWith("save_course_exam_schedule", {
        p_run_id: "course-a",
        p_title: "Reviewed new schedule",
        p_visible_from: exam.visible_from,
        p_starts_at: exam.starts_at,
        p_ends_at: exam.ends_at,
        p_pass_percent: exam.pass_percent,
        p_version: 2,
      }),
    );
  },
);
