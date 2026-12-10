import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  act,
  cleanup,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import i18n from "../../lib/i18n";
import { DashboardCustomization } from "./layout-settings";
import { PersonalizedWidgets, TeachingDayWidget } from "./personal";
import {
  defaultDashboardPreferences,
  teachingDaySchema,
  teachingLink,
} from "./personal-api";

const fake = vi.hoisted(() => ({
  rpc: vi.fn(),
  saveDownload: vi.fn(),
  downloadCourseDocument: vi.fn(),
  responses: {} as Record<string, unknown>,
  errors: {} as Record<string, unknown>,
}));
vi.mock("../../lib/supabase", () => ({ db: () => fake }));
vi.mock("../files/api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../files/api")>()),
  saveDownload: fake.saveDownload,
}));
vi.mock("../learning/api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../learning/api")>()),
  downloadCourseDocument: fake.downloadCourseDocument,
}));
const clients: QueryClient[] = [];
const claim = "6ed51acb-935b-44e2-bd87-fc8eb55d77a7";

function day() {
  return {
    day: "2026-11-16",
    time_zone: "Europe/Berlin",
    sessions: [
      {
        id: "cb3c83b2-c8d5-4755-a562-afc069e49877",
        claim_id: claim,
        job_id: "1722aa1e-16be-4ca3-8064-fe81e49752ae",
        title: "Fictional Linux course",
        customer_name: "Fictional client",
        starts_at: "2026-11-16T08:00:00Z",
        ends_at: "2026-11-16T11:00:00Z",
        time_zone: "Europe/Berlin",
        delivery_type: "online",
        location: "https://example.invalid/class",
        documents: [
          {
            id: "dc294aa7-19fc-4577-a6c7-963713607c4e",
            name: "Fictional handout.pdf",
          },
        ],
        preparation: {
          materials_ready: false,
          location_ready: false,
          contact_ready: false,
          version: 0,
        },
      },
    ],
  };
}

beforeEach(async () => {
  await i18n.changeLanguage("de");
  fake.responses = {
    dashboard_preferences: { ...defaultDashboardPreferences, version: 2 },
    teaching_day: day(),
  };
  fake.errors = {};
  fake.saveDownload.mockReset().mockResolvedValue(undefined);
  fake.rpc.mockReset().mockImplementation((name: string) => {
    const request = {
      abortSignal: () => request,
      then: (resolve: (value: unknown) => unknown) =>
        Promise.resolve(fake.responses[name]).then((data) =>
          resolve({ data, error: fake.errors[name] ?? null }),
        ),
    };
    return request;
  });
});
afterEach(() => {
  cleanup();
  clients.splice(0).forEach((c) => c.clear());
});

function mount(view: React.ReactNode) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  clients.push(client);
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter>{view}</MemoryRouter>
    </QueryClientProvider>,
  );
  return client;
}

const cards = {
  teaching_day: (
    <section aria-label="Teaching fixture">Teaching fixture</section>
  ),
  followups: (
    <section aria-label="Follow-up fixture">Follow-up fixture</section>
  ),
};
describe("personal dashboard", () => {
  it("shows explicitly shared contact, exact resource links and shared progress without changing private checkbox state", async () => {
    const payload = day(),
      run = "27e70a15-c7e3-4234-ad6b-d810610be31b";
    Object.assign(payload.sessions[0], {
      course_run_id: run,
      course_contact: {
        name: "Fictional selected contact",
        email: "course@example.invalid",
        phone: "+49 40 123",
      },
      shared_preparation: { done: 1, total: 2 },
      course_resources: [
        {
          id: "e980ed88-5a96-435f-afb6-2abb01faef88",
          version_id: "50cbe43b-6594-4299-b876-a4c81273911b",
          name: "Agreed original V1.pdf",
          sha256: "a".repeat(64),
          category: "material",
        },
      ],
      course_resource_count: 12,
      document_count: 3,
    });
    fake.responses.teaching_day = payload;
    mount(<TeachingDayWidget actor="actor-a" />);
    expect(
      await screen.findByRole("link", { name: "course@example.invalid" }),
    ).toHaveAttribute("href", "mailto:course%40example.invalid");
    expect(screen.getByRole("link", { name: "+49 40 123" })).toHaveAttribute(
      "href",
      "tel:+4940123",
    );
    expect(
      screen.getByText("1 von 2 Vorbereitungspunkten erledigt"),
    ).toBeVisible();
    await userEvent.click(
      screen.getByRole("button", {
        name: "Agreed original V1.pdf herunterladen",
      }),
    );
    expect(fake.downloadCourseDocument).toHaveBeenCalledWith(
      "resource",
      "e980ed88-5a96-435f-afb6-2abb01faef88",
      "Agreed original V1.pdf",
    );
    expect(
      screen.getByRole("link", {
        name: "Alle freigegebenen Kursunterlagen öffnen",
      }),
    ).toHaveAttribute("href", `/courses/${run}/workspace#course-materials`);
    expect(
      screen.getByText("11 weitere freigegebene Fassungen im Kursbereich."),
    ).toBeVisible();
    expect(
      screen.getByRole("link", { name: "Weitere Auftragsunterlagen öffnen" }),
    ).toHaveAttribute(
      "href",
      `/jobs/${payload.sessions[0].job_id}#job-documents`,
    );
    expect(
      screen.getByRole("checkbox", {
        name: "Unterlagen geprüft und vorbereitet",
      }),
    ).not.toBeChecked();
    await act(async () => {
      await i18n.changeLanguage("en");
    });
    expect(screen.getByText("1 of 2 preparation items complete")).toBeVisible();
  });
  it("treats legacy payloads as unavailable shared context rather than fabricated completed preparation", () => {
    const parsed = teachingDaySchema.parse(day()).sessions[0];
    expect(parsed.course_run_id).toBeNull();
    expect(parsed.course_contact).toBeNull();
    expect(parsed.shared_preparation).toBeNull();
    expect(parsed.course_resources).toEqual([]);
  });
  it("keeps both teaching times but shows assignment actions only once and respects a paused course workspace", async () => {
    const payload = day();
    const run = "27e70a15-c7e3-4234-ad6b-d810610be31b";
    Object.assign(payload.sessions[0], {
      course_run_id: run,
      course_materials_available: false,
    });
    payload.sessions.push({
      ...payload.sessions[0],
      id: "cb3c83b2-c8d5-4755-a562-afc069e49878",
      starts_at: "2026-11-16T13:00:00Z",
      ends_at: "2026-11-16T15:00:00Z",
      location: "https://example.invalid/afternoon",
    });
    fake.responses.teaching_day = payload;
    mount(<TeachingDayWidget actor="actor-a" />);
    expect(
      await screen.findByRole("link", { name: "Kurs ansehen" }),
    ).toHaveAttribute("href", `/courses?run=${run}`);
    expect(
      screen.getAllByRole("link", { name: "Fictional Linux course" }),
    ).toHaveLength(2);
    expect(
      screen.getAllByRole("checkbox", {
        name: "Unterlagen geprüft und vorbereitet",
      }),
    ).toHaveLength(1);
    expect(
      screen.getAllByRole("button", {
        name: "Fictional handout.pdf herunterladen",
      }),
    ).toHaveLength(1);
    expect(
      screen.queryByRole("link", {
        name: "Alle freigegebenen Kursunterlagen öffnen",
      }),
    ).toBeNull();
    expect(screen.getByText(/09:00/)).toBeVisible();
    expect(screen.getByText(/14:00/)).toBeVisible();
  });
  it("loads saved hidden cards and persists reordered draft only after server confirmation", async () => {
    const user = userEvent.setup();
    fake.responses.dashboard_preferences = {
      ...defaultDashboardPreferences,
      hidden_widgets: ["activity", "followups"],
      version: 2,
    };
    mount(
      <>
        <DashboardCustomization actor="actor-a" />
        <PersonalizedWidgets actor="actor-a" widgets={cards} />
      </>,
    );
    const customize = await screen.findByRole("button", {
      name: "Dashboard anpassen",
    });
    await waitFor(() => expect(customize).toBeEnabled());
    expect(screen.queryByText("Follow-up fixture")).not.toBeInTheDocument();
    await user.click(customize);
    expect(
      screen.queryByRole("checkbox", { name: "Zuletzt hinzugefügte Dateien" }),
    ).not.toBeInTheDocument();
    await user.click(
      screen.getByRole("checkbox", { name: "Verwaltung: nächste Schritte" }),
    );
    await user.click(
      screen.getByRole("button", {
        name: "Verwaltung: nächste Schritte nach oben",
      }),
    );
    let resolve!: (data: unknown) => void;
    fake.responses.save_dashboard_preferences = new Promise(
      (r) => (resolve = r),
    );
    await user.click(
      screen.getByRole("button", { name: "Dashboard speichern" }),
    );
    expect(screen.queryByText("Follow-up fixture")).not.toBeInTheDocument();
    expect(fake.rpc).toHaveBeenLastCalledWith("save_dashboard_preferences", {
      p_expected_version: 2,
      p_payload: {
        widget_order: [
          "followups",
          "activity",
          "contracts",
          "files",
          "teaching_day",
        ],
        hidden_widgets: ["activity"],
      },
    });
    await act(async () =>
      resolve({
        widget_order: [
          "followups",
          "activity",
          "contracts",
          "files",
          "teaching_day",
        ],
        hidden_widgets: ["activity"],
        version: 3,
      }),
    );
    expect(
      await screen.findByRole("region", { name: "Follow-up fixture" }),
    ).toBeVisible();
    expect(
      screen.queryByRole("button", { name: "Dashboard speichern" }),
    ).not.toBeInTheDocument();
  });
  it("keeps a conflicting draft and offers explicit reload without overwriting current server state", async () => {
    const user = userEvent.setup();
    mount(
      <>
        <DashboardCustomization actor="actor-a" />
        <PersonalizedWidgets actor="actor-a" widgets={cards} />
      </>,
    );
    const customize = screen.getByRole("button", {
      name: "Dashboard anpassen",
    });
    await waitFor(() => expect(customize).toBeEnabled());
    await user.click(customize);
    await user.click(
      screen.getByRole("checkbox", { name: "Verwaltung: nächste Schritte" }),
    );
    fake.errors.save_dashboard_preferences = { code: "PT409" };
    await user.click(
      screen.getByRole("button", { name: "Dashboard speichern" }),
    );
    expect(
      await screen.findByText(/Dashboard wurde inzwischen geändert/),
    ).toBeVisible();
    expect(
      screen.getByRole("checkbox", { name: "Verwaltung: nächste Schritte" }),
    ).not.toBeChecked();
    expect(screen.getByText("Follow-up fixture")).toBeInTheDocument();
    fake.responses.dashboard_preferences = {
      ...defaultDashboardPreferences,
      hidden_widgets: ["teaching_day"],
      version: 3,
    };
    await user.click(
      screen.getByRole("button", { name: "Gespeicherte Auswahl neu laden" }),
    );
    await waitFor(() =>
      expect(
        screen.getByRole("checkbox", { name: "Mein Unterrichtstag" }),
      ).not.toBeChecked(),
    );
    expect(
      screen.getByRole("checkbox", { name: "Verwaltung: nächste Schritte" }),
    ).toBeChecked();
  });
  it("renders authorized course files and HTTPS link and waits for actual checklist save", async () => {
    const user = userEvent.setup();
    mount(<TeachingDayWidget actor="actor-a" />);
    const panel = await screen.findByRole("region", {
      name: "Mein Unterrichtstag",
    });
    expect(
      await within(panel).findByRole("link", {
        name: "Unterrichtslink öffnen",
      }),
    ).toHaveAttribute("href", "https://example.invalid/class");
    await user.click(
      within(panel).getByRole("button", {
        name: "Fictional handout.pdf herunterladen",
      }),
    );
    await waitFor(() =>
      expect(fake.saveDownload).toHaveBeenCalledWith(
        "dc294aa7-19fc-4577-a6c7-963713607c4e",
        "Fictional handout.pdf",
      ),
    );
    let resolve!: (data: unknown) => void;
    fake.responses.save_teaching_preparation = new Promise(
      (r) => (resolve = r),
    );
    const checkbox = within(panel).getByRole("checkbox", {
      name: "Unterlagen geprüft und vorbereitet",
    });
    await user.click(checkbox);
    expect(checkbox).not.toBeChecked();
    expect(checkbox).toBeDisabled();
    const updated = day();
    updated.sessions[0].preparation.materials_ready = true;
    updated.sessions[0].preparation.version = 1;
    fake.responses.teaching_day = updated;
    await act(async () => resolve(updated.sessions[0].preparation));
    await waitFor(() => expect(checkbox).toBeChecked());
    expect(fake.rpc).toHaveBeenCalledWith("save_teaching_preparation", {
      p_claim_id: claim,
      p_item: "materials_ready",
      p_done: true,
      p_expected_version: 0,
    });
  });
  it("does not make authored unsafe teaching locations executable and translates without refetch", async () => {
    const unsafe = day();
    unsafe.sessions[0].location = "javascript:alert(1)";
    fake.responses.teaching_day = unsafe;
    mount(<TeachingDayWidget actor="actor-a" />);
    expect(await screen.findByText("Fictional Linux course")).toBeVisible();
    expect(
      screen.queryByRole("link", { name: "Unterrichtslink öffnen" }),
    ).not.toBeInTheDocument();
    const count = fake.rpc.mock.calls.length;
    await act(async () => {
      await i18n.changeLanguage("en");
    });
    expect(
      screen.getByRole("region", { name: "My teaching day" }),
    ).toBeVisible();
    expect(fake.rpc).toHaveBeenCalledTimes(count);
    for (const bad of [
      "javascript:alert(1)",
      "http://example.invalid",
      "https://user:secret@example.invalid",
      "//example.invalid",
    ])
      expect(teachingLink(bad)).toBeNull();
  });
});

it("refreshes the preparation version after a conflict so the lecturer can retry", async () => {
  const user = userEvent.setup();
  mount(<TeachingDayWidget actor="actor-a" />);
  const checkbox = await screen.findByRole("checkbox", {
    name: "Unterlagen geprüft und vorbereitet",
  });
  const updated = day();
  updated.sessions[0].preparation.version = 1;
  updated.sessions[0].preparation.contact_ready = true;
  fake.responses.teaching_day = updated;
  fake.errors.save_teaching_preparation = { code: "40001" };
  await user.click(checkbox);
  await waitFor(() =>
    expect(
      screen.getByRole("checkbox", {
        name: "Ansprechperson und Kontaktweg geklärt",
      }),
    ).toBeChecked(),
  );
  await waitFor(() => expect(checkbox).toBeEnabled());
  delete fake.errors.save_teaching_preparation;
  fake.responses.save_teaching_preparation = updated.sessions[0].preparation;
  await user.click(checkbox);
  await waitFor(() =>
    expect(fake.rpc).toHaveBeenCalledWith("save_teaching_preparation", {
      p_claim_id: claim,
      p_item: "materials_ready",
      p_done: true,
      p_expected_version: 1,
    }),
  );
});

it("refreshes the teaching day at the profile-zone midnight after a clock change", async () => {
  vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
  try {
    vi.setSystemTime(new Date("2030-10-27T22:59:59Z"));
    fake.responses.teaching_day = {
      day: "2030-10-27",
      time_zone: "Europe/Berlin",
      sessions: [],
    };
    mount(<TeachingDayWidget actor="actor-a" />);
    await act(() => vi.advanceTimersByTimeAsync(50));
    expect(screen.getByText("2030-10-27 · Europe/Berlin")).toBeVisible();
    fake.responses.teaching_day = {
      day: "2030-10-28",
      time_zone: "Europe/Berlin",
      sessions: [],
    };
    await act(() => vi.advanceTimersByTimeAsync(1100));
    expect(screen.getByText("2030-10-28 · Europe/Berlin")).toBeVisible();
    expect(
      fake.rpc.mock.calls.filter(([name]) => name === "teaching_day"),
    ).toHaveLength(2);
  } finally {
    cleanup();
    vi.useRealTimers();
  }
});

it("distinguishes both teaching instants inside the repeated hour", async () => {
  const payload = day();
  payload.day = "2030-10-27";
  payload.sessions[0].starts_at = "2030-10-27T00:45:00Z";
  payload.sessions[0].ends_at = "2030-10-27T01:15:00Z";
  payload.sessions[0].time_zone = "UTC";
  fake.responses.teaching_day = payload;
  mount(<TeachingDayWidget actor="actor-a" />);
  expect(await screen.findByText(/02:45 UTC\+02:00/)).toHaveAttribute(
    "datetime",
    payload.sessions[0].starts_at,
  );
  expect(screen.getByText(/02:15 UTC\+01:00/)).toHaveAttribute(
    "datetime",
    payload.sessions[0].ends_at,
  );
});
