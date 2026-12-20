/** Exercise the dedicated app entrance, route selection and revoked browser data. */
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
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import i18n from "../lib/i18n";
import type { AcademyBrandLinks } from "../features/branding/academy-brand-links-schema";
import type { AcademyBrandingSettings } from "../features/branding/academy-branding-schema";
import type { CourseWorkspace } from "../features/learning/api";
import { App, PortalUpdateProvider } from "./app";

vi.mock("@edition-routes", () => import("./academy-routes"));
vi.mock("@edition-help", () => import("../features/help/academy-catalog"));
vi.mock(
  "@edition-course-offers",
  () => import("../features/operations/course-offers.academy"),
);
vi.mock("virtual:pwa-register/react", () => ({
  useRegisterSW: () => ({
    needRefresh: [false, vi.fn()],
    updateServiceWorker: vi.fn(),
  }),
}));

const fake = vi.hoisted(() => ({
  installation: "c23c5015-398f-4d6a-9dd2-f7bb1d8b27ca",
  edition: "customer-self-hosted" as
    "customer-self-hosted" | "customer-managed",
  rpc: vi.fn(),
  from: vi.fn(),
  signOut: vi.fn(),
  profile: true,
  language: "en",
  licence: "active",
  actor: "fictional-admin" as string | null,
  returnedInstallation: "c23c5015-398f-4d6a-9dd2-f7bb1d8b27ca",
  foreignCourse: false,
  initialPassword: false,
  registerAvailable: false,
  attendanceVersion: 0,
  examRequired: false,
  canCreateDraft: false,
  draftAttempts: 0,
  creatorDraft: null as Record<string, unknown> | null,
  notificationRead: false,
  publication: null as { published: boolean; capacity: number | null } | null,
  publicationAttempts: 0,
  administration: false as boolean | "management",
  brandLinks: null as (AcademyBrandLinks & { version: number }) | null,
  brandName: null as string | null,
  brandSettings: null as AcademyBrandingSettings | null,
  brandLogo: null as string | null,
  appIcon: { version: 0, custom: false },
  brandLinkConflict: false,
  draftScheduleRevision: 1,
  withdrawalAvailable: false,
  withdrawn: false,
}));
vi.mock("../lib/installation-brand", async (load) => {
  const source = await load<typeof import("../lib/installation-brand")>();
  return {
    ...source,
    portalInternalEdition: false,
    installationBrand: {
      ...source.internalInstallationBrand,
      installationId: fake.installation,
      get edition() {
        return fake.edition;
      },
      name: "Fictional Academy",
      shortName: "Fictional",
    },
  };
});
vi.mock("../features/auth/auth-context", () => ({
  useAuth: () => ({
    session: fake.actor && {
      user: { id: fake.actor },
      access_token: "fictional-session",
    },
    loading: false,
    error: false,
  }),
}));
vi.mock("../features/auth/password-api", () => ({
  saveNativePassword: async () => {
    fake.initialPassword = false;
  },
}));
vi.mock("../features/learning/course-chat-live", () => ({
  useCourseChatLive: vi.fn(),
}));
vi.mock("../lib/supabase", () => ({
  isConfigured: true,
  db: () => ({
    rpc: fake.rpc,
    from: fake.from,
    auth: {
      signOut: fake.signOut,
      updateUser: async () => {
        fake.initialPassword = false;
        return { error: null };
      },
      getSession: async () => ({
        error: null,
        data: {
          session: fake.actor
            ? { user: { id: fake.actor }, access_token: "fictional-session" }
            : null,
        },
      }),
    },
  }),
}));

const id = "52b7ddee-2166-485a-bcee-04d0eea958d1";
const sessionId = "455d72a6-0bd7-4a8e-b708-1c3128322c8e";
const learnerId = "62886692-0412-46e9-8401-ab3bc955b18d";
const start = new Date(Date.now() - 7_200_000).toISOString();
const end = new Date(Date.now() - 3_600_000).toISOString();
const session = {
  id: sessionId,
  starts_at: start,
  ends_at: end,
  attendance: null,
  minutes: null,
  version: 0,
  can_check_in: false,
  can_verify: true,
};
const workspace: CourseWorkspace = {
  id,
  title: "Fictional course room",
  description: "Protected course briefing",
  syllabus: "Workshop syllabus",
  time_zone: "Australia/Brisbane",
  venue: "",
  delivery_type: "online",
  ended: false,
  lms_enabled: true,
  access: {
    manager: true,
    teacher: false,
    learner: false,
    client: false,
    staff: true,
    lms_enabled: true,
  },
  meeting_link: {
    url: "https://meet.example.invalid/session",
    version: 2,
    can_edit: true,
  },
  contact: null,
  contact_options: [],
  settings_version: 0,
  exams: { required: false, version: null, can_edit: false, documents: [] },
  sessions: [],
  preparation: [],
  resources: [
    {
      id: "resource-a",
      name: "Scanned workbook.pdf",
      version: 1,
      version_id: id,
      sha256: "a".repeat(64),
      category: "material",
      can_remove: true,
      ownership_kind: "lecturer",
      audience: "all",
      acknowledged: false,
    },
  ],
  share_options: [],
  questions: [],
  notebook: null,
  feedback: null,
  feedback_summary: null,
  quiz: null,
  completion: null,
  roster: [],
  attendance_history: [],
  repeat_request: null,
};

function open(path = "/") {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: 0 } },
  });
  const app = () => (
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[path]}>
        <PortalUpdateProvider>
          <App />
        </PortalUpdateProvider>
      </MemoryRouter>
    </QueryClientProvider>
  );
  const view = render(app());
  return { client, rerender: () => view.rerender(app()) };
}

beforeEach(async () => {
  await i18n.changeLanguage("en");
  vi.stubGlobal(
    "matchMedia",
    vi.fn(() => ({
      matches: false,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    })),
  );
  fake.profile = true;
  fake.language = "en";
  fake.edition = "customer-self-hosted";
  fake.licence = "active";
  fake.actor = "fictional-admin";
  fake.initialPassword = false;
  fake.signOut.mockReset().mockResolvedValue({ error: null });
  fake.returnedInstallation = fake.installation;
  fake.foreignCourse = false;
  fake.registerAvailable = false;
  fake.attendanceVersion = 0;
  fake.examRequired = false;
  fake.canCreateDraft = false;
  fake.draftAttempts = 0;
  fake.creatorDraft = null;
  fake.notificationRead = false;
  fake.publication = null;
  fake.publicationAttempts = 0;
  fake.administration = false;
  fake.brandLinks = null;
  fake.brandName = null;
  fake.brandSettings = null;
  fake.brandLogo = null;
  fake.appIcon = { version: 0, custom: false };
  fake.brandLinkConflict = false;
  fake.draftScheduleRevision = 1;
  fake.withdrawalAvailable = false;
  fake.withdrawn = false;
  fake.rpc.mockImplementation(
    (
      name: string,
      input?: {
        p_action?: string;
        p_draft_id?: string;
        p_payload?: unknown;
        p_capacity?: number;
        p_support_url?: string | null;
        p_privacy_url?: string | null;
        p_legal_url?: string | null;
        p_terms_url?: string | null;
        p_expected_version?: number;
        p_expected_brand_version?: number;
        p_expected_links_version?: number;
        p_name?: string | null;
        p_short_name?: string | null;
        p_theme_color?: string | null;
      },
    ) => {
      let data: unknown;
      let error = null;
      switch (name) {
        case "installation_capabilities":
          data = {
            installation_id: fake.returnedInstallation,
            edition: fake.edition,
            licence_status: fake.licence,
            customer_ready: false,
            lms_available: false,
            marketplace_available: false,
            company_premium_switch_available: false,
          };
          break;
        case "academy_pwa_icon":
          data = {
            installation_id: fake.returnedInstallation,
            ...fake.appIcon,
          };
          break;
        case "clear_academy_pwa_icon":
          if (input?.p_expected_version === fake.appIcon.version) {
            fake.appIcon = { version: fake.appIcon.version + 1, custom: false };
            data = {
              installation_id: fake.returnedInstallation,
              ...fake.appIcon,
            };
          } else {
            error = { code: "PT409" };
          }
          break;
        case "academy_public_logo":
          data = {
            installation_id: fake.returnedInstallation,
            version: fake.brandLogo ? 1 : 0,
            png_base64: fake.brandLogo,
          };
          break;
        case "academy_public_branding":
          data = {
            installation_id: fake.returnedInstallation,
            version: fake.brandName ? 1 : 0,
            name: fake.brandName,
            short_name: fake.brandName ? "Training" : null,
            theme_color: fake.brandName ? "#284554" : null,
            ...fake.brandSettings,
          };
          break;
        case "academy_public_brand_links":
          data = {
            installation_id: fake.returnedInstallation,
            version: 0,
            support_url: null,
            privacy_url: null,
            legal_url: null,
            terms_url: null,
            ...fake.brandLinks,
          };
          break;
        case "save_academy_white_label":
          if (fake.brandLinkConflict) {
            error = { code: "PT409" };
          } else {
            fake.brandLinks = {
              version: (input?.p_expected_links_version ?? 0) + 1,
              support_url: input?.p_support_url ?? null,
              privacy_url: input?.p_privacy_url ?? null,
              legal_url: input?.p_legal_url ?? null,
              terms_url: input?.p_terms_url ?? null,
            };
            const nextBranding = {
              name: input?.p_name ?? null,
              short_name: input?.p_short_name ?? null,
              theme_color: input?.p_theme_color ?? null,
            };
            const updated = Object.entries(nextBranding).some(
              ([field, value]) =>
                value !==
                ((fake.brandSettings as Record<string, unknown> | null)?.[
                  field
                ] ?? null),
            );
            fake.brandSettings = {
              installation_id: fake.installation,
              version: (input?.p_expected_brand_version ?? 0) + Number(updated),
              ...nextBranding,
            };
            data = {
              branding: fake.brandSettings,
              links: { installation_id: fake.installation, ...fake.brandLinks },
            };
          }
          break;
        case "portal_access":
          if (!fake.profile) error = { code: "42501" };
          else if (fake.initialPassword) error = { code: "PT428" };
          data = fake.profile;
          break;
        case "my_course_workspaces":
          data = fake.withdrawn
            ? []
            : [{ ...workspace, starts_at: null, ends_at: null }];
          break;
        case "course_workspace":
          if (fake.foreignCourse || fake.withdrawn) error = { code: "42501" };
          data =
            fake.foreignCourse || fake.withdrawn
              ? null
              : {
                  ...workspace,
                  sessions: fake.registerAvailable ? [session] : [],
                  access:
                    fake.actor === "fictional-learner"
                      ? {
                          ...workspace.access,
                          manager: false,
                          staff: false,
                          learner: true,
                        }
                      : workspace.access,
                  exams: { ...workspace.exams, required: fake.examRequired },
                };
          break;
        case "course_content_studio":
          data = {
            can_edit: fake.licence === "active",
            published_version: 0,
            published_content: { modules: [] },
            published_at: null,
            draft_version: 0,
            draft_base_version: 0,
            draft_content: null,
            versions: [],
          };
          break;
        case "course_submissions":
          data = {
            enabled: false,
            can_manage:
              fake.licence === "active" && fake.actor !== "fictional-learner",
            can_upload: false,
            entries: [],
            next: null,
          };
          break;
        case "course_evaluations":
          data = {
            completed: true,
            writable: false,
            targets: [],
            mine: [],
            summaries: [],
          };
          break;
        case "course_class_options":
          if (fake.foreignCourse || fake.withdrawn) error = { code: "42501" };
          data = {
            version: 0,
            can_edit:
              fake.licence === "active" && fake.actor !== "fictional-learner",
            current: null,
            classes: [],
            courses: [],
          };
          break;
        case "course_withdrawal_window":
          data = {
            deadline_at: fake.withdrawalAvailable
              ? "2039-11-20T09:00:00Z"
              : null,
            can_withdraw: fake.withdrawalAvailable,
          };
          break;
        case "cancel_own_course_enrolment":
          fake.withdrawn = true;
          data = null;
          break;
        case "course_session_register":
          data = {
            session_id: sessionId,
            starts_at: start,
            ends_at: end,
            time_zone: workspace.time_zone,
            evidence: [],
            history: [],
            rows: [
              {
                user_id: learnerId,
                name: "Fictional register entry",
                status: fake.attendanceVersion ? "present" : null,
                arrival_at: null,
                departure_at: null,
                note: "",
                version: fake.attendanceVersion,
              },
            ],
          };
          break;
        case "save_course_session_attendance":
          fake.attendanceVersion++;
          data = {
            status: "present",
            version: fake.attendanceVersion,
            minutes: 60,
          };
          break;
        case "import_course_session_attendance":
          fake.attendanceVersion++;
          data = { saved: 1 };
          break;
        case "course_welcome_content":
          data = {
            version: 1,
            description: "Fictional welcome",
            objectives: "",
            joining_instructions: "",
            published_at: null,
          };
          break;
        case "course_chat_rooms":
          data = [
            { id: "room-a", title: "Fictional text chat", can_post: true },
          ];
          break;
        case "course_chat_messages":
        case "course_enrolments":
        case "course_enrolment_candidates":
        case "academy_course_instructor_candidates":
          data = [];
          break;
        case "academy_course_draft_options":
          data = fake.canCreateDraft
            ? {
                organisations: [{ id: learnerId, name: "Fictional Training" }],
                templates: [{ id: sessionId, title: "Fictional template" }],
              }
            : null;
          break;
        case "notification_inbox":
          data = {
            items: [
              {
                id: learnerId,
                kind: "chat_message",
                title: "Fictional course notice",
                created_at: start,
                read_at: fake.notificationRead ? end : null,
                href: `/courses/${id}/workspace#course-chat`,
              },
            ],
            unread_count: fake.notificationRead ? 0 : 1,
            as_of: end,
            quiet_active: false,
          };
          break;
        case "mark_notifications":
          fake.notificationRead = true;
          data = 1;
          break;
        case "course_creator_drafts":
          data = fake.creatorDraft ? [fake.creatorDraft] : [];
          break;
        case "course_creator_draft_action":
          if (input?.p_action === "save") {
            const revision = Number(fake.creatorDraft?.revision ?? 0) + 1;
            const snapshot = input.p_payload as { content: { title: string } };
            fake.creatorDraft = {
              id: input.p_draft_id,
              title: snapshot.content.title,
              revision,
              updated_at: start,
              state: "editing",
              course_run_id: null,
              next_action: null,
              payload: snapshot,
            };
            data = fake.creatorDraft;
          } else if (input?.p_action === "create_course") {
            fake.draftAttempts++;
            if (fake.draftAttempts === 1) error = { code: "unavailable" };
            else {
              fake.creatorDraft = {
                ...fake.creatorDraft,
                revision: Number(fake.creatorDraft?.revision) + 1,
                state: "created",
                course_run_id: id,
                next_action: "course",
                payload: null,
              };
              data = fake.creatorDraft;
            }
          }
          break;
        case "academy_course_publication":
          data = fake.publication;
          break;
        case "academy_administration":
          data = fake.administration
            ? {
                can_write: fake.licence === "active",
                can_create_management:
                  fake.licence === "active" && fake.administration === true,
                organisations: [],
                accounts: [],
              }
            : null;
          break;
        case "academy_personal_settings":
          data = {
            display_name: "Practice learner",
            appearance: {
              language: fake.language,
              theme: "system",
              version: 0,
            },
          };
          break;
        case "academy_timetable":
          data = { rows: [], next: null };
          break;
        case "academy_save_draft_schedule":
          fake.draftScheduleRevision++;
          // The receipt retains the previously confirmed session ID.
          data = {
            revision: fake.draftScheduleRevision,
            time_zone: "Australia/Brisbane",
            delivery_type: "online",
            venue: "Fictional venue update",
            sessions: [{ id: sessionId, starts_at: start, ends_at: end }],
          };
          break;
        case "academy_draft_schedule":
          data = {
            revision: fake.draftScheduleRevision,
            time_zone: "Australia/Brisbane",
            delivery_type: "online",
            venue: "",
            sessions: [{ id: sessionId, starts_at: start, ends_at: end }],
          };
          break;
        case "academy_publish_course":
          fake.publicationAttempts++;
          if (fake.publicationAttempts === 1) error = { code: "PT409" };
          else data = fake.publication = { published: true, capacity: 3 };
          break;
        case "academy_set_course_capacity":
          data = fake.publication = {
            published: true,
            capacity: input?.p_capacity ?? null,
          };
          break;
        default:
          throw new Error("Unexpected RPC: " + name);
      }
      const result = Promise.resolve({ data, error });
      const request = { abortSignal: () => result };
      return Object.assign(result, request, {
        setHeader: () => Object.assign(result, request),
      });
    },
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

it("opens the branded register deep link and reloads the exact server-confirmed row", async () => {
  fake.registerAvailable = true;
  open(`/courses/${id}/workspace#course-register`);
  expect(
    await screen.findByText("Fictional register entry", {}, { timeout: 5000 }),
  ).toBeVisible();
  expect(screen.getByRole("link", { name: "Attendance" })).toHaveAttribute(
    "aria-current",
    "location",
  );
  await userEvent.click(screen.getByRole("button", { name: "Present" }));
  expect(await screen.findByText("Current status: Present")).toBeVisible();
  expect(fake.rpc).toHaveBeenCalledWith(
    "save_course_session_attendance",
    expect.objectContaining({
      p_run_id: id,
      p_session_id: sessionId,
      p_user_id: learnerId,
      p_expected_version: 0,
    }),
  );
  expect(
    screen.getByLabelText("Choose validated PDF evidence"),
  ).not.toBeVisible();
  await userEvent.click(
    screen.getByText("Import, export or attach attendance evidence"),
  );
  expect(screen.getByLabelText("Choose validated PDF evidence")).toBeVisible();
  expect(
    screen.getByText("Import attendance from CSV, XLSX or JSON"),
  ).toBeVisible();
});

it("previews the exact branded session's CSV and imports it only on confirmation", async () => {
  fake.registerAvailable = true;
  open(`/courses/${id}/workspace#course-register`);
  const user = userEvent.setup();
  await user.click(
    await screen.findByText("Import, export or attach attendance evidence"),
  );
  await user.click(
    screen.getByText("Import attendance from CSV, XLSX or JSON"),
  );
  const bytes = new TextEncoder().encode(
    `user_id,name,status,arrival_at,departure_at,note,reason\n${learnerId},File name,present,,,Fictional import note,\n`,
  );
  const file = new File([bytes], "attendance.csv", { type: "text/csv" });
  Object.defineProperty(file, "arrayBuffer", {
    value: async () => bytes.buffer,
  });
  await user.upload(
    screen.getByLabelText("Review CSV, XLSX or JSON file"),
    file,
  );
  const confirm = await screen.findByRole("button", {
    name: "Confirm and save 1 change",
  });
  expect(screen.getByText(/Reviewed course session:/)).toBeVisible();
  expect(screen.getByText(learnerId)).toBeVisible();
  expect(screen.queryByText("File name")).toBeNull();
  expect(
    fake.rpc.mock.calls.some(
      ([name]) => name === "import_course_session_attendance",
    ),
  ).toBe(false);
  await user.click(confirm);
  expect(await screen.findByText("Saved 1 change.")).toBeVisible();
  expect(await screen.findByText("Current status: Present")).toBeVisible();
  expect(fake.rpc).toHaveBeenCalledWith("import_course_session_attendance", {
    p_run_id: id,
    p_session_id: sessionId,
    p_rows: [
      {
        user_id: learnerId,
        status: "present",
        arrival_at: null,
        departure_at: null,
        note: "Fictional import note",
        reason: "",
        expected_version: 0,
      },
    ],
  });
});

it("opens the course hub without activating the full edition and reuses scoped active workspaces", async () => {
  open("/");
  const course = await screen.findByRole(
    "link",
    {
      name: "Fictional course room",
    },
    { timeout: 5000 },
  );
  await userEvent.click(course);
  expect(
    await screen.findByRole(
      "heading",
      { name: "Fictional course room", level: 1 },
      { timeout: 5000 },
    ),
  ).toBeVisible();
  expect(
    await screen.findByRole("button", { name: "Edit welcome content" }),
  ).toBeVisible();
  expect(
    screen.getByRole("button", { name: "Edit meeting link" }),
  ).toBeVisible();
  expect(screen.getByRole("button", { name: /acknowledge/i })).toBeVisible();
  const navigation = screen.getByRole("navigation", {
    name: "Course workspace sections",
  });
  await userEvent.click(
    within(navigation).getByRole("link", {
      name: "Teaching team",
    }),
  );
  expect(
    await screen.findByRole("heading", { name: "Assign instructors" }),
  ).toBeVisible();
  expect(
    screen.getByText(
      "Assign every course session to an active instructor in this academy.",
    ),
  ).toBeVisible();
  await userEvent.click(
    within(navigation).getByRole("link", { name: "Course chat" }),
  );
  expect(await screen.findByRole("textbox", { name: "Message" })).toBeVisible();
  const chatPicker = screen.getByLabelText("Attach file");
  expect(chatPicker).toBeVisible();
  expect(
    screen.getByRole("link", { name: "Fictional Academy" }),
  ).toHaveAttribute("href", "/learning");
  expect(
    screen.queryByRole("link", {
      name: /contracts|marketplace|readiness|manage course/i,
    }),
  ).toBeNull();
  await userEvent.click(
    within(navigation).getByRole("link", { name: "Materials" }),
  );
  expect(await screen.findByText("Scanned workbook.pdf")).toBeVisible();
  expect(screen.queryByRole("button", { name: /unshare/i })).toBeNull();
  const materialPicker = screen.getByLabelText("Choose file");
  expect(materialPicker).toBeVisible();
  await userEvent.click(
    within(navigation).getByRole("link", { name: "Enrolments" }),
  );
  const participantImportPicker = await screen.findByLabelText(
    "CSV, XLSX or JSON file",
  );
  expect(participantImportPicker).toHaveAttribute("accept", ".csv,.xlsx,.json");
  expect([...document.querySelectorAll('input[type="file"]')]).toEqual([
    materialPicker,
    participantImportPicker,
  ]);
  expect(fake.from).not.toHaveBeenCalled();
  expect(fake.rpc.mock.calls.map(([name]) => name)).toEqual(
    expect.arrayContaining([
      "installation_capabilities",
      "portal_access",
      "my_course_workspaces",
      "academy_course_draft_options",
    ]),
  );
});

it.each([
  "/jobs",
  `/jobs/${id}`,
  "/replacements",
  "/contracts",
  "/finance",
  "/accounting",
  "/timesheets",
  "/client",
  "/admin/accounts",
])(
  "keeps the old portal bookmark %s outside self-hosted Academy",
  async (path) => {
    open(path);
    expect(
      await screen.findByRole("heading", {
        name: "This page could not be found.",
      }),
    ).toBeVisible();
    expect(
      screen.getByRole("link", { name: "Go to overview" }),
    ).toHaveAttribute("href", "/");
    expect(
      fake.rpc.mock.calls.every(([name]) =>
        [
          "academy_public_branding",
          "academy_public_brand_links",
          "academy_public_logo",
        ].includes(name),
      ),
    ).toBe(true);
    expect(fake.from).not.toHaveBeenCalled();
  },
);

it("keeps German staff access for the managed Academy on a course deep link", async () => {
  fake.edition = "customer-managed";
  fake.language = "de";
  fake.publication = { published: false, capacity: null };
  await i18n.changeLanguage("de");
  open(`/courses/${id}/workspace#course-instructors`);
  expect(
    await screen.findByRole(
      "heading",
      { name: "Lehrteam zuweisen" },
      { timeout: 5000 },
    ),
  ).toBeVisible();
  expect(
    screen.getByText(
      "Weise alle Kurstermine einer aktiven Lehrkraft dieser Akademie zu.",
    ),
  ).toBeVisible();
  await userEvent.click(screen.getByRole("link", { name: "Kursübersicht" }));
  expect(
    await screen.findByRole("heading", { name: "Kursfreigabe" }),
  ).toBeVisible();
  expect(
    screen.queryByRole("link", {
      name: /Honorar|Vertrag|Rechnung|Auftragsbörse/,
    }),
  ).toBeNull();
});

async function openAcademyCreator(user: ReturnType<typeof userEvent.setup>) {
  await user.click(await screen.findByText("Saved course drafts"));
  await user.click(
    screen.getByRole("button", { name: "Start a new course draft" }),
  );
  const dialog = within(
    await screen.findByRole("dialog", { name: "Create course draft" }),
  );
  await dialog.findByLabelText("Start 1", undefined, { timeout: 5000 });
  return dialog;
}

it("keeps keyboard focus in the shared course schedule when adding and removing draft sessions", async () => {
  fake.canCreateDraft = true;
  open("/learning");
  const user = userEvent.setup();
  const dialog = await openAcademyCreator(user);
  await user.click(dialog.getByRole("button", { name: "Dates" }));
  const firstStart = dialog.getByLabelText("Start 1");
  fireEvent.change(firstStart, { target: { value: "2039-01-02T09:00" } });

  const add = dialog.getByRole("button", { name: "Add session" });
  add.focus();
  await user.keyboard("{Enter}");
  expect(dialog.getByLabelText("Start 2")).toHaveFocus();

  dialog.getByRole("button", { name: "Remove 2" }).focus();
  await user.keyboard("{Enter}");
  expect(dialog.queryByLabelText("Start 2")).toBeNull();
  await waitFor(() => expect(firstStart).toHaveFocus());
  expect(firstStart).toHaveValue("2039-01-02T09:00");
});

it("recovers a shared Academy draft and retries course creation without creating an offer", async () => {
  fake.canCreateDraft = true;
  open("/learning");
  const user = userEvent.setup();
  const initial = await openAcademyCreator(user);
  await user.selectOptions(initial.getByLabelText("Organisation"), learnerId);
  await user.type(initial.getByLabelText("Title"), "Course from local academy");
  await user.click(initial.getByRole("button", { name: /^Next$/ }));
  await user.click(initial.getByRole("button", { name: /^Next$/ }));
  await user.selectOptions(
    initial.getByLabelText("Time zone"),
    "Australia/Brisbane",
  );
  fireEvent.change(initial.getByLabelText("Start 1"), {
    target: { value: "2039-01-02T09:00" },
  });
  fireEvent.change(initial.getByLabelText("End 1"), {
    target: { value: "2039-01-02T10:00" },
  });
  await user.click(initial.getByRole("button", { name: "Add session" }));
  expect(initial.getByLabelText("Start 2")).toHaveFocus();
  fireEvent.change(initial.getByLabelText("Start 2"), {
    target: { value: "2039-01-09T09:00" },
  });
  fireEvent.change(initial.getByLabelText("End 2"), {
    target: { value: "2039-01-09T10:00" },
  });
  expect(
    await initial.findByText("Draft saved on the server.", undefined, {
      timeout: 3000,
    }),
  ).toBeVisible();
  expect(fake.draftAttempts).toBe(0);
  await user.keyboard("{Escape}");
  await user.click(await screen.findByRole("button", { name: "Resume" }));
  const resumed = within(
    await screen.findByRole("dialog", { name: "Create course draft" }),
  );
  expect(await resumed.findByLabelText("Start 2")).toHaveValue(
    "2039-01-09T09:00",
  );
  expect(resumed.getByLabelText("Title")).toHaveValue(
    "Course from local academy",
  );
  expect(resumed.getByLabelText("Organisation")).toHaveValue(learnerId);
  expect(resumed.getByLabelText("Time zone")).toHaveValue("Australia/Brisbane");
  await user.click(
    await resumed.findByRole("button", {
      name: /^Review and save$/,
    }),
  );
  expect(resumed.queryByRole("button", { name: /offer/i })).toBeNull();

  const save = resumed.getByRole("button", { name: /^Save draft$/ });
  await user.click(save);
  expect(
    await resumed.findByText(/The change could not be saved/),
  ).toBeVisible();
  expect(fake.draftAttempts).toBe(1);
  await waitFor(() => expect(save).toBeEnabled());
  await user.click(save);
  await waitFor(() => expect(fake.draftAttempts).toBe(2));
  expect(
    await screen.findByRole(
      "heading",
      { name: "Fictional course room" },
      { timeout: 4000 },
    ),
  ).toBeVisible();

  const writes = fake.rpc.mock.calls
    .filter(
      ([name, payload]) =>
        name === "course_creator_draft_action" &&
        payload.p_action === "create_course",
    )
    .map(([, data]) => data);
  expect(writes).toHaveLength(2);
  expect(writes[0]).toMatchObject({
    p_draft_id: expect.any(String),
    p_expected_revision: expect.any(Number),
    p_payload: {
      next_action: "course",
      content: { title: "Course from local academy" },
      run: {
        organisation_id: learnerId,
        template_id: "",
        time_zone: "Australia/Brisbane",
        sessions: [
          {
            starts_at: "2039-01-01T23:00:00.000Z",
            ends_at: "2039-01-02T00:00:00.000Z",
          },
          {
            starts_at: "2039-01-08T23:00:00.000Z",
            ends_at: "2039-01-09T00:00:00.000Z",
          },
        ],
      },
    },
  });
  expect(writes[1]).toEqual(writes[0]);
});

it("publishes only academy guides and sends API readers to the API page", async () => {
  fake.actor = null;
  fake.brandName = "Fictional Training Centre";
  open("/help?topic=academy-assessments");
  expect(
    // Help loads through the lazy edition and route boundaries on a cold run.
    await screen.findByRole("link", { name: "Training" }, { timeout: 4000 }),
  ).toHaveAttribute("href", "/help");
  expect(fake.rpc).toHaveBeenCalledWith(
    "academy_public_logo",
    {},
    { get: true },
  );
  expect(
    await screen.findByRole("heading", {
      name: "Exams, attendance and completion",
      level: 2,
    }),
  ).toBeVisible();
  expect(
    screen.getByRole("link", { name: "API & integrations" }),
  ).toHaveAttribute("href", "/api");
  expect(screen.queryByRole("link", { name: /Swagger|OpenAPI/ })).toBeNull();
  expect(
    screen.queryByRole("link", { name: /Job marketplace/i }),
  ).not.toBeInTheDocument();
  expect(
    screen.getByRole("link", { name: "Open section in the portal" }),
  ).toHaveAttribute("href", "/learning");
});

it("updates the signed-out Academy tab icon and restores the signed fallback", async () => {
  fake.actor = null;
  fake.brandLogo =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jR2sAAAAASUVORK5CYII=";
  vi.stubGlobal(
    "URL",
    class extends URL {
      static createObjectURL() {
        return "blob:fictional-academy-logo";
      }
      static revokeObjectURL() {}
    },
  );
  const favicon = document.createElement("link");
  favicon.rel = "icon";
  favicon.href = "/icons/icon-192.png";
  const touchIcon = document.createElement("link");
  touchIcon.rel = "apple-touch-icon";
  touchIcon.href = "/icons/apple-touch-icon.png";
  document.head.append(favicon, touchIcon);
  try {
    const page = open("/login");
    await waitFor(() =>
      expect(favicon).toHaveAttribute(
        "href",
        `data:image/png;base64,${fake.brandLogo}`,
      ),
    );
    expect(touchIcon).toHaveAttribute(
      "href",
      `data:image/png;base64,${fake.brandLogo}`,
    );

    fake.brandLogo = null;
    await act(async () =>
      page.client.invalidateQueries({ queryKey: ["academy-public-logo"] }),
    );
    await waitFor(() =>
      expect(favicon).toHaveAttribute("href", "/icons/icon-192.png"),
    );
    expect(touchIcon).toHaveAttribute("href", "/icons/apple-touch-icon.png");
  } finally {
    favicon.remove();
    touchIcon.remove();
  }
});

it.each(["returned", "rejected"] as const)(
  "keeps the Academy session retryable after a %s sign-out failure",
  async (mode) => {
    // Only the native session transition may redirect away from protected data.
    const user = userEvent.setup();
    const view = open(`/courses/${id}/workspace`);
    expect(await screen.findByText("Protected course briefing")).toBeVisible();
    const button = screen.getByRole("button", { name: "Sign out" });
    if (mode === "returned")
      fake.signOut.mockResolvedValueOnce({ error: new Error("Unavailable") });
    else fake.signOut.mockRejectedValueOnce(new Error("Network unavailable"));

    await user.click(button);
    expect(
      await screen.findByText("Sign-out failed. Try again."),
    ).toBeVisible();
    expect(screen.getByText("Protected course briefing")).toBeVisible();
    expect(button).toBeEnabled();

    let complete!: (result: { error: null }) => void;
    fake.signOut.mockReturnValueOnce(
      new Promise((resolve) => {
        complete = resolve;
      }),
    );
    await user.click(button);
    expect(button).toBeDisabled();
    await user.click(button);
    expect(fake.signOut).toHaveBeenCalledTimes(2);
    await act(async () => {
      fake.actor = null;
      view.rerender();
      complete({ error: null });
    });
    expect(
      await screen.findByRole("heading", { name: "Fictional Academy" }),
    ).toBeVisible();
    expect(screen.queryByText("Protected course briefing")).toBeNull();
  },
);

it("documents included Premium LMS and Academy integration separately from the vendor portal", async () => {
  open("/help?area=administration&topic=academy-lms-access");
  expect(
    await screen.findByText(
      /does not have a separate per-company Premium switch/,
    ),
  ).toBeVisible();
  expect(screen.queryByText(/Administration → Companies/)).toBeNull();
  await userEvent.selectOptions(
    screen.getByRole("combobox", { name: "Topic area" }),
    "integrations",
  );
  await userEvent.click(
    screen.getByRole("link", { name: /^API keys and signed course webhooks/ }),
  );
  expect(
    screen.getByRole("heading", {
      name: "API keys and signed course webhooks",
      level: 2,
    }),
  ).toHaveFocus();
  expect(
    screen.getByText(/store the signing key on the receiver/),
  ).toBeVisible();
  expect(
    screen.getByRole("link", { name: "Open section in the portal" }),
  ).toHaveAttribute("href", "/administration");
});

it("opens the dedicated timetable through its main navigation link", async () => {
  open("/learning");
  await userEvent.click(await screen.findByRole("link", { name: "Timetable" }));
  expect(
    await screen.findByRole("heading", { name: "Timetable" }),
  ).toBeVisible();
  expect(
    await screen.findByText("There are no course sessions in this date range."),
  ).toBeVisible();
  expect(fake.rpc).toHaveBeenCalledWith(
    "academy_timetable",
    expect.objectContaining({
      p_from: expect.any(String),
      p_until: expect.any(String),
    }),
  );
});

it("opens the current learner's settings from its academy navigation", async () => {
  fake.actor = "fictional-learner";
  open("/learning");
  await userEvent.click(
    await screen.findByRole("link", { name: "Account settings" }),
  );
  expect(
    await screen.findByRole("heading", { name: "My settings" }),
  ).toBeVisible();
  expect(screen.getByDisplayValue("Practice learner")).toBeVisible();
});

it("opens local user administration only after the authority is confirmed", async () => {
  fake.administration = true;
  open("/learning");
  const link = await screen.findByRole("link", {
    name: "Academy administration",
  });
  await userEvent.click(link);
  expect(
    await screen.findByRole(
      "heading",
      { name: "Academy administration" },
      { timeout: 5000 },
    ),
  ).toBeVisible();
  expect(
    screen.getByRole("button", { name: "Save organisation" }),
  ).toBeVisible();
});

it("shows the published app icon and restores the signed package with the last read revision", async () => {
  fake.administration = true;
  fake.appIcon = { version: 6, custom: true };
  open("/administration");
  await userEvent.click(
    await screen.findByRole("button", { name: "Open White Label setup" }),
  );
  await userEvent.click(screen.getByText("Logo and app icons"));
  const icon = await screen.findByRole("img", { name: "Current app icon" });
  expect(icon).toHaveAttribute(
    "src",
    expect.stringContaining("variant=icon_512&version=6"),
  );
  await userEvent.click(
    screen.getByRole("button", { name: "Use package icon" }),
  );
  expect(fake.rpc.mock.calls.flat()).not.toContain("clear_academy_pwa_icon");
  await userEvent.click(
    screen.getByRole("button", { name: "Confirm package icon" }),
  );
  expect(await screen.findByText(/App icon saved/)).toBeVisible();
  expect(screen.getByRole("img", { name: "Current app icon" })).toHaveAttribute(
    "src",
    "/icons/apple-touch-icon.png",
  );
  expect(fake.rpc).toHaveBeenCalledWith("clear_academy_pwa_icon", {
    p_expected_version: 6,
  });
});

it("does not show administration or its navigation link to a learner", async () => {
  fake.actor = "fictional-learner";
  open("/administration");
  expect(
    await screen.findByText("Administration is unavailable to your account."),
  ).toBeVisible();
  expect(
    screen.queryByRole("link", { name: "Academy administration" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "Save organisation" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("heading", { name: "App icon" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("combobox", { name: "Navigation preview" }),
  ).toBeNull();
});

it.each([true, "management"] as const)(
  "keeps authorised Academy staff in the live course workspace (%s)",
  async (authority) => {
    fake.administration = authority;
    open(`/courses/${id}/workspace`);
    expect(await screen.findByText("Protected course briefing")).toBeVisible();
    expect(
      await screen.findByRole("link", { name: "Academy administration" }),
    ).toBeVisible();
    expect(
      screen.queryByRole("combobox", { name: "Navigation preview" }),
    ).toBeNull();
  },
);

it("edits a draft schedule using its last confirmed revision and stable session ID", async () => {
  fake.publication = { published: false, capacity: null };
  open(`/courses/${id}/workspace`);
  const user = userEvent.setup();
  await user.click(
    await screen.findByText("Edit draft schedule and venue", { exact: true }),
  );
  const venue = await screen.findByRole("textbox", {
    name: "Venue (optional)",
  });
  await user.type(venue, "Fictional venue update");
  await user.click(screen.getByRole("button", { name: "Save schedule" }));
  expect(await screen.findByText("Schedule saved.")).toBeVisible();
  expect(fake.rpc).toHaveBeenCalledWith("academy_save_draft_schedule", {
    p_course_id: id,
    p_expected_revision: 1,
    p_payload: {
      time_zone: "Australia/Brisbane",
      delivery_type: "online",
      venue: "Fictional venue update",
      sessions: [{ id: sessionId, starts_at: start, ends_at: end }],
    },
  });
});

it("rejects overlapping manually entered teaching days before sending a revision", async () => {
  fake.publication = { published: false, capacity: null };
  open(`/courses/${id}/workspace`);
  const user = userEvent.setup();
  await user.click(
    await screen.findByText("Edit draft schedule and venue", { exact: true }),
  );
  const first = within(await screen.findByRole("group", { name: "Session 1" }));
  await user.click(screen.getByRole("button", { name: "Add session" }));
  const second = within(screen.getByRole("group", { name: "Session 2" }));
  for (const label of ["Start", "End"]) {
    fireEvent.change(second.getByLabelText(label), {
      target: {
        value: (first.getByLabelText(label) as HTMLInputElement).value,
      },
    });
  }
  await user.click(screen.getByRole("button", { name: "Save schedule" }));
  expect(
    await screen.findByText(
      "Check the time zone and the start and end of each session.",
    ),
  ).toBeVisible();
  expect(fake.rpc).not.toHaveBeenCalledWith(
    "academy_save_draft_schedule",
    expect.anything(),
  );
});

it("extends the editable academy draft without replacing its retained session ID", async () => {
  fake.publication = { published: false, capacity: null };
  open(`/courses/${id}/workspace`);
  const user = userEvent.setup();
  await user.click(
    await screen.findByText("Edit draft schedule and venue", { exact: true }),
  );
  const first = within(await screen.findByRole("group", { name: "Session 1" }));
  fireEvent.change(first.getByLabelText("Start"), {
    target: { value: "2039-01-02T09:00" },
  });
  fireEvent.change(first.getByLabelText("End"), {
    target: { value: "2039-01-02T10:00" },
  });
  await user.click(screen.getByRole("button", { name: "Add session" }));
  const added = within(screen.getByRole("group", { name: "Session 2" }));
  fireEvent.change(added.getByLabelText("Start"), {
    target: { value: "2039-01-09T09:00" },
  });
  fireEvent.change(added.getByLabelText("End"), {
    target: { value: "2039-01-09T10:15" },
  });
  await user.click(screen.getByRole("button", { name: "Save schedule" }));
  expect(await screen.findByText("Schedule saved.")).toBeVisible();
  expect(fake.rpc).toHaveBeenCalledWith("academy_save_draft_schedule", {
    p_course_id: id,
    p_expected_revision: 1,
    p_payload: {
      time_zone: "Australia/Brisbane",
      delivery_type: "online",
      venue: "",
      sessions: [
        {
          id: sessionId,
          starts_at: "2039-01-01T23:00:00.000Z",
          ends_at: "2039-01-02T00:00:00.000Z",
        },
        {
          id: null,
          starts_at: "2039-01-08T23:00:00.000Z",
          ends_at: "2039-01-09T00:15:00.000Z",
        },
      ],
    },
  });
});

it("confirms course publication online and retries the reviewed capacity", async () => {
  fake.publication = { published: false, capacity: null };
  open(`/courses/${id}/workspace`);
  const user = userEvent.setup();
  const capacity = await screen.findByRole("spinbutton", {
    name: "Maximum group size",
  });
  await user.type(capacity, "3");
  await user.click(screen.getByRole("button", { name: "Publish course" }));
  expect(fake.publicationAttempts).toBe(0);
  const review = within(screen.getByRole("dialog", { name: "Publish course" }));
  const confirm = () =>
    user.click(review.getByRole("button", { name: "Confirm" }));
  await confirm();
  expect(
    await review.findByText(/Publication was not confirmed/),
  ).toBeVisible();
  expect(screen.queryByText(/Course published/)).not.toBeInTheDocument();
  await confirm();
  expect(
    await screen.findByText("Course published. Maximum group size 3."),
  ).toBeVisible();
  expect(
    fake.rpc.mock.calls.filter(([name]) => name === "academy_publish_course"),
  ).toEqual([
    ["academy_publish_course", { p_course_id: id, p_capacity: 3 }],
    ["academy_publish_course", { p_course_id: id, p_capacity: 3 }],
  ]);
});

it("reviews a revised capacity against the current confirmed group size", async () => {
  const logError = vi.spyOn(console, "error");
  fake.publication = { published: true, capacity: 3 };
  open(`/courses/${id}/workspace`);
  const user = userEvent.setup();
  const capacity = await screen.findByRole("spinbutton", {
    name: "Maximum group size",
  });
  const change = screen.getByRole("button", { name: "Change group size" });
  expect(change).toBeDisabled();
  await user.clear(capacity);
  expect(change).toBeDisabled();
  await user.type(capacity, "5");
  expect(change).toBeEnabled();
  await user.clear(capacity);
  await user.type(capacity, "3");
  expect(change).toBeDisabled();
  await user.clear(capacity);
  await user.type(capacity, "5");
  await user.click(change);
  expect(
    fake.rpc.mock.calls.some(
      ([name]) => name === "academy_set_course_capacity",
    ),
  ).toBe(false);
  await user.click(
    within(screen.getByRole("dialog", { name: "Change group size" })).getByRole(
      "button",
      { name: "Confirm" },
    ),
  );
  expect(
    await screen.findByText("Course published. Maximum group size 5."),
  ).toBeVisible();
  expect(
    screen.getByRole("button", { name: "Change group size" }),
  ).toBeDisabled();
  expect(fake.rpc).toHaveBeenCalledWith("academy_set_course_capacity", {
    p_course_id: id,
    p_expected_capacity: 3,
    p_capacity: 5,
  });
  expect(logError.mock.calls.map(([message]) => message)).not.toContainEqual(
    expect.stringContaining("Encountered two children with the same key"),
  );
});

it("keeps publication read-only in licence grace", async () => {
  fake.licence = "grace";
  fake.publication = { published: false, capacity: null };
  open(`/courses/${id}/workspace`);
  expect(await screen.findByText(/This course is a draft/)).toBeVisible();
  expect(
    screen.queryByRole("button", { name: "Publish course" }),
  ).not.toBeInTheDocument();
});

it("opens the branded inbox from the bell and saves read state on the server", async () => {
  open("/learning");
  const user = userEvent.setup();
  await user.click(await screen.findByLabelText(/^Notifications:.*1/));
  expect(await screen.findByText("Fictional course notice")).toBeVisible();
  await user.click(screen.getByRole("link", { name: "All notifications" }));
  expect(
    await screen.findByRole("heading", { name: "Notifications", level: 1 }),
  ).toBeVisible();
  const inbox = within(screen.getByRole("main"));
  await user.click(await inbox.findByRole("button", { name: "Mark as read" }));
  expect(fake.rpc).toHaveBeenCalledWith("mark_notifications", {
    p_ids: [learnerId],
    p_all_before: null,
    p_read: true,
  });
  expect(
    await inbox.findByRole("button", { name: "Mark as unread" }),
  ).toBeVisible();
  expect(
    screen.queryByRole("link", { name: /Notification settings|Preferences/i }),
  ).toBeNull();
  expect(fake.from).not.toHaveBeenCalled();
});

it("reads the same branded inbox in grace without exposing write controls", async () => {
  fake.licence = "grace";
  open("/notifications");
  const inbox = within(await screen.findByRole("main"));
  expect(await inbox.findByText("Fictional course notice")).toBeVisible();
  expect(
    screen.queryByRole("button", {
      name: /mark as read|read all notifications/i,
    }),
  ).toBeNull();
  expect(fake.rpc).not.toHaveBeenCalledWith(
    "mark_notifications",
    expect.anything(),
  );
});

it("renders the direct course link read-only in German even if individual resources are marked editable", async () => {
  await i18n.changeLanguage("de");
  fake.language = "de";
  fake.licence = "grace";
  open(`/courses/${id}/workspace#course-materials`);
  expect(await screen.findByText(/Lizenz-Kulanzfrist/)).toBeVisible();
  expect(await screen.findByText("Scanned workbook.pdf")).toBeVisible();
  expect(await screen.findByText("Fictional welcome")).toBeVisible();
  expect(fake.rpc.mock.calls.map(([name]) => name)).not.toContain(
    "course_chat_rooms",
  );
  await userEvent.click(screen.getByRole("link", { name: "Kurs-Chat" }));
  expect(
    await screen.findByRole("heading", { name: "Fictional text chat" }),
  ).toBeVisible();
  expect(
    screen.queryByRole("button", { name: /bearbeiten|zuweisen|entfernen/i }),
  ).toBeNull();
  expect(screen.queryByRole("textbox")).toBeNull();
  expect(fake.rpc.mock.calls.flat()).not.toContain(
    "course_enrolment_candidates",
  );
  expect(fake.rpc.mock.calls.flat()).not.toContain(
    "academy_course_instructor_candidates",
  );
});

it.each([true, false])(
  "offers interrupted creator edits only after Academy access revalidates (access: %s)",
  async (access) => {
    fake.canCreateDraft = true;
    const online = vi.spyOn(navigator, "onLine", "get").mockReturnValue(true);
    const { client } = open(`/learning?creator=${sessionId}&startCreator=1`);
    const title = "Fictional course edit before reconnect";
    fireEvent.change(await screen.findByLabelText("Title", { exact: true }), {
      target: { value: title },
    });
    online.mockReturnValue(false);
    fireEvent(window, new Event("offline"));
    expect(screen.queryByDisplayValue(title)).not.toBeInTheDocument();
    const exit = new Event("beforeunload", { cancelable: true });
    window.dispatchEvent(exit);
    expect(exit.defaultPrevented).toBe(true);

    fake.profile = access;
    online.mockReturnValue(true);
    fireEvent(window, new Event("online"));
    expect(screen.queryByDisplayValue(title)).not.toBeInTheDocument();
    if (access) {
      await userEvent.click(
        await screen.findByRole("button", { name: "Restore unsaved edits" }),
      );
      expect(
        await screen.findByLabelText("Title", { exact: true }),
      ).toHaveValue(title);
      await waitFor(() => expect(fake.creatorDraft).toMatchObject({ title }), {
        timeout: 3000,
      });
    } else {
      expect(
        await screen.findByText(/course area is unavailable/),
      ).toBeVisible();
      fake.profile = true;
      await client.invalidateQueries({ queryKey: ["academy-course-access"] });
      expect(
        await screen.findByLabelText("Title", { exact: true }),
      ).toHaveValue("");
      expect(
        screen.queryByRole("button", { name: "Restore unsaved edits" }),
      ).toBeNull();
    }
  },
);

it("discards the visible workspace offline and requires fresh operator proof on reconnect", async () => {
  const online = vi.spyOn(navigator, "onLine", "get").mockReturnValue(true);
  open(`/courses/${id}/workspace`);
  expect(await screen.findByText("Protected course briefing")).toBeVisible();
  online.mockReturnValue(false);
  fireEvent(window, new Event("offline"));
  expect(screen.queryByText("Protected course briefing")).toBeNull();
  fake.profile = false;
  online.mockReturnValue(true);
  fireEvent(window, new Event("online"));
  expect(screen.queryByText("Protected course briefing")).toBeNull();
  expect(await screen.findByText(/course area is unavailable/)).toBeVisible();
});

it.each([true, false])(
  "keeps the local curriculum hidden until the Academy profile revalidates (access: %s)",
  async (access) => {
    const online = vi.spyOn(navigator, "onLine", "get").mockReturnValue(true);
    const { client } = open(`/courses/${id}/workspace#course-curriculum`);
    fireEvent.click(await screen.findByRole("button", { name: "Add module" }));
    const title = "Fictional curriculum draft before Academy outage";
    fireEvent.change(screen.getByLabelText("Module title"), {
      target: { value: title },
    });
    expect(screen.getByRole("button", { name: title })).toBeVisible();
    online.mockReturnValue(false);
    fireEvent(window, new Event("offline"));
    expect(screen.queryByText(title)).not.toBeInTheDocument();

    fake.profile = access;
    online.mockReturnValue(true);
    fireEvent(window, new Event("online"));
    expect(screen.queryByText(title)).not.toBeInTheDocument();
    if (access) {
      expect(await screen.findByRole("button", { name: title })).toBeVisible();
    } else {
      expect(
        await screen.findByText(/course area is unavailable/),
      ).toBeVisible();
      fake.profile = true;
      await client.invalidateQueries({ queryKey: ["academy-course-access"] });
      await screen.findByRole("button", { name: "Add module" });
      expect(screen.queryByText(title)).not.toBeInTheDocument();
    }
  },
);

it.each([
  [
    "different installation",
    () => {
      fake.returnedInstallation = "different";
    },
  ],
  [
    "expired licence",
    () => {
      fake.licence = "expired";
    },
  ],
  [
    "closed operator profile",
    () => {
      fake.profile = false;
    },
  ],
])(
  "refuses a dedicated workspace with %s before querying course data",
  async (_, change) => {
    change();
    open(`/courses/${id}/workspace`);
    expect(await screen.findByText(/course area is unavailable/)).toBeVisible();
    expect(fake.rpc.mock.calls.flat()).not.toContain("course_workspace");
  },
);

it("withdraws private details after the current workspace's live scope is revoked", async () => {
  const page = open(`/courses/${id}/workspace`);
  expect(await screen.findByText("Protected course briefing")).toBeVisible();
  fake.foreignCourse = true;
  await act(async () =>
    page.client.invalidateQueries({ queryKey: ["course-workspace"] }),
  );
  const denied = await screen.findByRole("heading", {
    name: "This page could not be found.",
  });
  expect(denied).toHaveFocus();
  expect(screen.queryByText("Protected course briefing")).toBeNull();
});

it("rejects internal paths in the dedicated app without making protected backend requests", async () => {
  open("/admin/people");
  expect(await screen.findByRole("heading")).toHaveTextContent(
    /could not be found/i,
  );
  expect(fake.rpc).toHaveBeenCalledTimes(3);
  expect(fake.rpc).toHaveBeenCalledWith(
    "academy_public_logo",
    {},
    { get: true },
  );
  expect(fake.rpc).toHaveBeenCalledWith(
    "academy_public_branding",
    {},
    { get: true },
  );
  expect(fake.rpc).toHaveBeenCalledWith(
    "academy_public_brand_links",
    {},
    { get: true },
  );
  expect(fake.from).not.toHaveBeenCalled();
});

it.each([
  ["materials", "Materials", "Scanned workbook.pdf"],
  ["schedule", "Course dates", "Course dates"],
])(
  "restores the requested %s section after authentication",
  async (section, link, visibleText) => {
    fake.actor = null;
    const page = open(`/courses/${id}/workspace#course-${section}`);
    expect(
      await screen.findByRole("heading", { name: "Fictional Academy" }),
    ).toBeVisible();
    // The login panel replaces the global footer during the redirect.
    expect(new Set(fake.rpc.mock.calls.map(([name]) => name))).toEqual(
      new Set([
        "academy_public_branding",
        "academy_public_brand_links",
        "academy_public_logo",
      ]),
    );
    expect(fake.rpc).toHaveBeenCalledWith(
      "academy_public_branding",
      {},
      { get: true },
    );
    expect(fake.rpc).toHaveBeenCalledWith(
      "academy_public_brand_links",
      {},
      { get: true },
    );
    fake.actor = "fictional-learner";
    page.rerender();
    await waitFor(
      () => {
        const active = document.getElementById(`course-${section}`);
        expect(active).toHaveFocus();
        expect(
          within(active!).getByText(visibleText, { exact: true }),
        ).toBeVisible();
      },
      { timeout: 5000 },
    );
    expect(fake.rpc).toHaveBeenCalledWith("course_workspace", {
      p_run_id: id,
      p_projection: "browser_compact",
    });
    expect(screen.getByRole("link", { name: link })).toHaveAttribute(
      "aria-current",
      "location",
    );
  },
);

it("shows customer legal links before sign-in in German", async () => {
  await i18n.changeLanguage("de");
  fake.actor = null;
  fake.brandLinks = {
    version: 2,
    support_url: "https://help.example.invalid/contact",
    privacy_url: "https://academy.example.invalid/datenschutz",
    legal_url: "https://academy.example.invalid/impressum",
    terms_url: null,
  };
  open("/login");
  const links = await screen.findByRole("navigation", {
    name: "Support und Rechtliches",
  });
  expect(
    within(links).getByRole("link", { name: "Datenschutz" }),
  ).toHaveAttribute("href", "https://academy.example.invalid/datenschutz");
  expect(
    within(links).getByRole("link", { name: "Impressum" }),
  ).toHaveAttribute("rel", "noopener noreferrer");
  expect(
    within(links).queryByRole("link", { name: "Nutzungsbedingungen" }),
  ).toBeNull();
  expect(fake.rpc).toHaveBeenCalledTimes(3);
  expect(fake.rpc).toHaveBeenCalledWith(
    "academy_public_logo",
    {},
    { get: true },
  );
  expect(fake.rpc).toHaveBeenCalledWith(
    "academy_public_branding",
    {},
    { get: true },
  );
  expect(fake.rpc).toHaveBeenCalledWith(
    "academy_public_brand_links",
    {},
    { get: true },
  );
});

it("applies White Label branding and public links together in the active installation", async () => {
  fake.administration = true;
  open("/administration");
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Open White Label setup" }),
  );
  const support = await screen.findByLabelText("Support");
  const save = screen.getByRole("button", { name: "Apply settings" });

  await user.type(support, "http://example.invalid");
  expect(save).toBeDisabled();
  await user.clear(support);
  await user.type(support, "https://help.example.invalid");
  const name = screen.getByLabelText("Academy name");
  await user.clear(name);
  await user.type(name, "Fictional Active Academy");
  const shortName = screen.getByLabelText("Short name");
  await user.clear(shortName);
  await user.type(shortName, "Active Academy");
  await user.click(save);
  expect(await screen.findByText("Settings applied.")).toBeVisible();
  await user.click(screen.getByRole("button", { name: "Close" }));
  expect(document.title).toBe("Fictional Active Academy");
  const footer = await screen.findByRole("navigation", {
    name: "Support and legal information",
  });
  expect(within(footer).getByRole("link", { name: "Support" })).toHaveAttribute(
    "href",
    "https://help.example.invalid",
  );
  expect(fake.rpc).toHaveBeenCalledWith("save_academy_white_label", {
    p_expected_brand_version: 0,
    p_expected_links_version: 0,
    p_name: "Fictional Active Academy",
    p_short_name: "Active Academy",
    p_theme_color: "#172b4b",
    p_support_url: "https://help.example.invalid",
    p_privacy_url: null,
    p_legal_url: null,
    p_terms_url: null,
  });

  await user.click(
    screen.getByRole("button", { name: "Open White Label setup" }),
  );
  await user.clear(await screen.findByLabelText("Support"));
  await user.click(screen.getByRole("button", { name: "Apply settings" }));
  expect(await screen.findByText("Settings applied.")).toBeVisible();
  await user.click(screen.getByRole("button", { name: "Close" }));
  await waitFor(() =>
    expect(
      screen.queryByRole("navigation", {
        name: "Support and legal information",
      }),
    ).toBeNull(),
  );
  expect(fake.brandLinks?.version).toBe(2);
});

it("keeps the administrator's draft until they reload links from the server after a conflict", async () => {
  fake.administration = true;
  fake.brandLinkConflict = true;
  open("/administration");
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Open White Label setup" }),
  );
  const support = await screen.findByLabelText("Support");
  await user.type(support, "https://draft.example.invalid");
  await user.click(screen.getByRole("button", { name: "Apply settings" }));
  expect(
    await screen.findByText(/The settings were updated elsewhere/),
  ).toBeVisible();
  expect(support).toHaveValue("https://draft.example.invalid");
  expect(
    screen.queryByRole("navigation", { name: "Support and legal information" }),
  ).toBeNull();
  fake.brandLinks = {
    version: 1,
    support_url: "https://published.example.invalid",
    privacy_url: null,
    legal_url: null,
    terms_url: null,
  };
  await user.click(
    screen.getByRole("button", { name: "Reload current settings" }),
  );
  await waitFor(() =>
    expect(support).toHaveValue("https://published.example.invalid"),
  );
});

it("offers only the active learner a confirmed withdrawal and removes the selected course workspace", async () => {
  fake.actor = "fictional-learner";
  fake.withdrawalAvailable = true;
  open(`/courses/${id}/workspace`);
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Withdraw from course" }),
  );
  expect(fake.withdrawn).toBe(false);
  await user.click(
    within(screen.getByRole("dialog")).getByRole("button", { name: "Confirm" }),
  );
  expect(
    await screen.findByText(/No course workspaces are available/),
  ).toBeVisible();
  expect(screen.queryByText("Scanned workbook.pdf")).toBeNull();
  expect(fake.rpc).toHaveBeenCalledWith("cancel_own_course_enrolment", {
    p_course_run_id: id,
  });
});

it.each([false, true])(
  "shows the academy learner exam route only when required (%s)",
  async (required) => {
    fake.actor = "fictional-learner";
    fake.examRequired = required;
    open(`/courses/${id}/workspace#course-exam`);
    expect(
      await screen.findByRole("heading", { name: "Fictional course room" }),
    ).toBeVisible();
    const link = screen.queryByRole("link", { name: "Exam" });
    if (required) {
      expect(link).toHaveAttribute("aria-current", "location");
      expect(screen.getByText("Exam required")).toBeVisible();
    } else {
      expect(link).toBeNull();
      expect(screen.queryByRole("region", { name: "Course exam" })).toBeNull();
    }
    expect(document.querySelector('input[type="file"]')).toBeNull();
    expect(fake.rpc.mock.calls.flat()).not.toContain(
      "set_course_exam_required",
    );
  },
);

it("selects the exact course assignment after a signed-out learner authenticates", async () => {
  const assignment = "ab628193-c26e-46ae-b00c-76c248b2df01";
  fake.actor = null;
  const page = open(
    `/courses/${id}/workspace?assignment=${assignment}#course-submissions`,
  );
  expect(
    await screen.findByRole("heading", { name: "Fictional Academy" }),
  ).toBeVisible();
  expect(fake.rpc).not.toHaveBeenCalledWith(
    "course_workspace",
    expect.anything(),
  );

  fake.actor = "fictional-learner";
  page.rerender();
  await waitFor(
    () =>
      expect(fake.rpc).toHaveBeenCalledWith("course_assignments", {
        p_run_id: id,
        p_assignment_id: assignment,
        p_offset: 0,
      }),
    { timeout: 5000 },
  );
});

it("opens the requested Academy course section after required password setup", async () => {
  fake.actor = null;
  fake.initialPassword = true;
  const page = open(`/courses/${id}/workspace#course-materials`);
  expect(
    await screen.findByRole("heading", { name: "Fictional Academy" }),
  ).toBeVisible();
  fake.actor = "fictional-learner";
  page.rerender();
  const password = await screen.findByLabelText("New password");
  expect(fake.rpc).not.toHaveBeenCalledWith(
    "course_workspace",
    expect.anything(),
  );

  const user = userEvent.setup();
  await user.type(password, "Fictional!Pass427");
  await user.click(screen.getByRole("button", { name: "Set password" }));
  await waitFor(
    () => {
      const materials = document.getElementById("course-materials");
      expect(materials).toHaveFocus();
      expect(
        within(materials!).getByText("Scanned workbook.pdf"),
      ).toBeVisible();
    },
    { timeout: 5000 },
  );
});
