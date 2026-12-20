import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { PersonDetails } from "./api";
import i18n from "../../lib/i18n";
import { PeopleDirectory, PersonProfile } from "./people";

const fixture = vi.hoisted(() => ({
  rpc: vi.fn(),
  avatar: vi.fn(),
  roles: vi.fn(),
  download: vi.fn(),
}));
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc: fixture.rpc }) }));
vi.mock("../files/api", () => ({ saveDownload: fixture.download }));
vi.mock("../../lib/queries", () => ({
  topicsQuery: {
    queryKey: ["topics"],
    queryFn: async () => [],
  },
  userRolesQuery: (id: string) => ({
    queryKey: ["user-roles", id],
    queryFn: fixture.roles,
  }),
}));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: "viewer" } } }),
}));
vi.mock("../profile/avatar", () => ({
  Avatar: ({ userId }: { userId: string }) => {
    fixture.avatar(userId);
    return null;
  },
}));
vi.mock("../accounts/person-actions", () => ({
  PersonManagementActions: () => null,
}));
vi.mock("../accounts/person-expertise", () => ({
  PersonExpertise: () => null,
}));
vi.mock("../accounts/unavailable-person", () => ({
  UnavailablePerson: () => <p>Profile unavailable</p>,
}));
vi.mock("./person-contact", () => ({ PersonContact: () => null }));

const clients: QueryClient[] = [];
const person: PersonDetails = {
  id: "target",
  luminovia_user_id: "fictional-ref",
  display_name: "Fictional profile",
  bio_de: "",
  bio_en: "",
  time_zone: "UTC",
  country: "",
  languages: [],
  labels: [],
  topics: [],
  teaching_experience: "",
  teaching_minutes: 0,
};

function setup(path = "/people") {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: 15000 } },
  });
  clients.push(client);
  function show() {
    render(
      <QueryClientProvider client={client}>
        <MemoryRouter initialEntries={[path]}>
          <Routes>
            <Route path="/people" element={<PeopleDirectory />} />
            <Route path="/people/:id" element={<PersonProfile />} />
          </Routes>
        </MemoryRouter>
      </QueryClientProvider>,
    );
  }
  return { client, show };
}

beforeEach(async () => {
  await i18n.changeLanguage("en");
  fixture.roles.mockResolvedValue(["lecturer"]);
});
afterEach(() => {
  cleanup();
  clients.splice(0).forEach((client) => client.clear());
  vi.resetAllMocks();
  vi.useRealTimers();
});

it("retries role resolution before selecting a company lecturer directory", async () => {
  fixture.roles
    .mockRejectedValueOnce(new Error("temporary failure"))
    .mockResolvedValue(["client"]);
  fixture.rpc.mockImplementation(() => {
    const response = Promise.resolve({
      data: { items: [], next_cursor: null },
      error: null,
    });
    return Object.assign(response, { abortSignal: () => response });
  });
  setup().show();
  const retry = await screen.findByRole("button", { name: "Try again" });
  expect(fixture.rpc).not.toHaveBeenCalledWith(
    "people_directory",
    expect.anything(),
  );
  fireEvent.click(retry);
  await waitFor(() =>
    expect(fixture.rpc).toHaveBeenCalledWith(
      "company_lecturer_feedback",
      expect.anything(),
    ),
  );
  expect(fixture.rpc).not.toHaveBeenCalledWith(
    "people_directory",
    expect.anything(),
  );
});

it("debounces the directory request and aborts a superseded server read", async () => {
  const signals = new Map<string, AbortSignal>();
  fixture.rpc.mockImplementation(
    (_name: string, { p_search: search }: { p_search: string }) => {
      const response =
        search === "First"
          ? new Promise(() => {})
          : Promise.resolve({ data: [], error: null });
      return Object.assign(response, {
        abortSignal: (signal: AbortSignal) => {
          signals.set(search, signal);
          return response;
        },
      });
    },
  );
  setup().show();
  await screen.findByText("No matching profiles.");
  const search = screen.getByRole("searchbox", { name: "Search people" });
  vi.useFakeTimers();
  for (const value of ["F", "Fi", "Fir", "Firs", "First"]) {
    fireEvent.change(search, { target: { value } });
    await act(() => vi.advanceTimersByTimeAsync(15));
  }
  expect(fixture.rpc.mock.calls).toHaveLength(1);
  expect([...signals.keys()]).toEqual([""]);
  await act(() => vi.advanceTimersByTimeAsync(235));
  expect([...signals.keys()]).toEqual(["", "First"]);
  fireEvent.change(search, { target: { value: "Final" } });
  await act(() => vi.advanceTimersByTimeAsync(251));
  expect([...signals.keys()]).toEqual(["", "First", "Final"]);
  expect(signals.get("First")?.aborted).toBe(true);
  expect(signals.get("Final")?.aborted).toBe(false);
  fireEvent.change(search, { target: { value: "  Final  " } });
  await act(() => vi.advanceTimersByTimeAsync(251));
  expect(fixture.rpc.mock.calls).toHaveLength(3);
});

it("keeps paging available after searching with surrounding spaces", async () => {
  const rows = Array.from({ length: 25 }, (_, index) => ({
    ...person,
    id: `instructor-${index}`,
    display_name: `Fictional instructor ${index}`,
    rating_average: 0,
    review_count: 0,
  }));
  fixture.rpc.mockImplementation(() => {
    const response = Promise.resolve({ data: rows, error: null });
    return Object.assign(response, { abortSignal: () => response });
  });
  setup().show();
  await screen.findByRole("heading", { name: "Fictional instructor 0" });
  fireEvent.change(screen.getByRole("searchbox", { name: "Search people" }), {
    target: { value: "  instructor  " },
  });
  await waitFor(() =>
    expect(fixture.rpc).toHaveBeenLastCalledWith(
      "people_directory",
      expect.objectContaining({ p_search: "instructor" }),
    ),
  );
  const more = await screen.findByRole("button", {
    name: "Show more profiles",
  });
  expect(more).toBeEnabled();
  fireEvent.click(more);
  expect(
    screen.getByRole("heading", { name: "Fictional instructor 24" }),
  ).toBeVisible();
});

it("mounts avatars for 24 results at a time without refetching the directory", async () => {
  const rows = Array.from({ length: 50 }, (_, i) => ({
    ...person,
    id: "instructor-" + i,
    display_name: "Fictional instructor " + i,
    rating_average: 0,
    review_count: 0,
  }));
  fixture.rpc.mockImplementation(() => {
    const response = Promise.resolve({ data: rows, error: null });
    return Object.assign(response, { abortSignal: () => response });
  });
  setup().show();
  await screen.findByRole("heading", { name: "Fictional instructor 0" });
  expect(screen.getAllByRole("article")).toHaveLength(24);
  expect(new Set(fixture.avatar.mock.calls.flat())).toHaveLength(24);
  fireEvent.click(screen.getByRole("button", { name: "Show more profiles" }));
  expect(screen.getAllByRole("article")).toHaveLength(48);
  expect(new Set(fixture.avatar.mock.calls.flat())).toHaveLength(48);
  fireEvent.click(screen.getByRole("button", { name: "Show more profiles" }));
  expect(screen.getAllByRole("article")).toHaveLength(50);
  expect(
    screen.queryByRole("button", { name: "Show more profiles" }),
  ).toBeNull();
  expect(fixture.rpc).toHaveBeenCalledTimes(1);
});

it.each(["directory", "profile"] as const)(
  "selects the reader language and falls back in the %s",
  async (surface) => {
    const bilingual = {
      ...person,
      bio_de: "Deutscher Profiltext",
      bio_en: "English biography",
      rating_average: 0,
      review_count: 0,
    };
    const onlyGerman = {
      ...bilingual,
      id: "german-only",
      display_name: "German only",
      bio_en: "",
    };
    fixture.rpc.mockImplementation((name: string) => {
      const response = Promise.resolve({
        data:
          name === "people_directory"
            ? [bilingual, onlyGerman]
            : name === "person_profile"
              ? bilingual
              : [],
        error: null,
      });
      return Object.assign(response, { abortSignal: () => response });
    });
    setup(surface === "directory" ? "/people" : "/people/target").show();
    expect(await screen.findByText("English biography")).toBeVisible();
    expect(screen.queryAllByText("Deutscher Profiltext")).toHaveLength(
      surface === "directory" ? 1 : 0,
    );
    await act(() => i18n.changeLanguage("de"));
    expect(screen.queryByText("English biography")).not.toBeInTheDocument();
    expect(screen.getAllByText("Deutscher Profiltext")).toHaveLength(
      surface === "directory" ? 2 : 1,
    );
  },
);

it("uses the active chat contact cache for a verified person", async () => {
  fixture.rpc.mockImplementation(async (name: string) => ({
    data: name === "person_profile" ? person : [],
    error: null,
  }));
  const { client, show } = setup("/people/target");
  client.setQueryData(["chat-contacts", "viewer"], [{ id: "target" }]);
  show();
  expect(
    await screen.findByRole("link", { name: "Send message" }),
  ).toHaveAttribute("href", "/chats?contact=target");
  expect(fixture.rpc.mock.calls.map(([name]) => name)).not.toContain(
    "chat_contacts",
  );

  fixture.rpc.mockImplementation(async (name: string) => ({
    data: name === "person_profile" ? person : null,
    error: name === "chat_contacts" ? new Error("forbidden") : null,
  }));
  await act(() =>
    client.invalidateQueries({ queryKey: ["chat-contacts", "viewer"] }),
  );
  await waitFor(() =>
    expect(
      screen.queryByRole("link", { name: "Send message" }),
    ).not.toBeInTheDocument(),
  );
});

it.each(["management", "lecturer"])(
  "limits directory status to management for %s",
  async (role) => {
    fixture.roles.mockResolvedValue([role]);
    const data = [
      {
        ...person,
        rating_average: 0,
        review_count: 0,
        readiness: {
          confirmed_after_invite: true,
          setup: true,
          booking: "contract",
        },
      },
    ];
    fixture.rpc.mockImplementation(() => {
      const response = Promise.resolve({ data, error: null });
      return Object.assign(response, { abortSignal: () => response });
    });
    setup().show();
    await screen.findByRole("heading", { name: person.display_name });
    for (const label of [
      "Email confirmed",
      "Set up",
      "Valid contract missing",
    ]) {
      expect(Boolean(screen.queryByText(label))).toBe(role === "management");
    }
    expect(fixture.rpc).toHaveBeenCalledTimes(1);
  },
);

it("shows staff JSON planning directly on the lecturer profile", async () => {
  fixture.roles.mockResolvedValue(["management"]);
  fixture.rpc.mockImplementation(async (name: string) => ({
    data: name === "person_profile" ? person : [],
    error: null,
  }));
  const { client, show } = setup("/people/target");
  client.setQueryData(["chat-contacts", "viewer"], [{ id: "target" }]);
  show();
  const planning = await screen.findByRole(
    "button",
    { name: "JSON planning" },
    { timeout: 5000 },
  );
  expect(planning).toBeVisible();
  expect(planning.closest("details")).toBeNull();
  const message = screen.getByRole("link", { name: "Send message" });
  expect(message).toBeVisible();

  fixture.roles.mockResolvedValue(["client"]);
  await act(() =>
    client.invalidateQueries({ queryKey: ["user-roles", "viewer"] }),
  );
  await waitFor(() => expect(planning).not.toBeInTheDocument());
  expect(message).toBeVisible();
});

it.each([
  ["/people/viewer", false],
  ["/people/target", true],
] as const)(
  "skips contact discovery for %s when it cannot offer messaging",
  async (path, denied) => {
    fixture.rpc.mockImplementation(async (name: string) => ({
      data: name === "person_profile" ? person : [],
      error:
        name === "person_profile" && denied ? new Error("forbidden") : null,
    }));
    setup(path).show();
    await screen.findByText(
      denied ? "Profile unavailable" : "Fictional profile",
    );
    expect(fixture.rpc.mock.calls.map(([name]) => name)).not.toContain(
      "chat_contacts",
    );
  },
);

it("links company viewers back to /courses and renders reviews without moderation controls", async () => {
  fixture.roles.mockResolvedValue(["client"]);
  fixture.rpc.mockImplementation(async (name: string) => ({
    data:
      name === "person_profile"
        ? person
        : name === "lecturer_reviews"
          ? [
              {
                id: "review-1",
                course_run_id: "run-1",
                course_title: "Course A",
                rating: 5,
                comment: "Great course",
                version: 1,
                created_at: "2026-01-01T10:00:00Z",
                updated_at: "2026-01-01T10:00:00Z",
                mine: false,
                reviewer_label: "participant",
                reviewer_id: null,
              },
            ]
          : [],
    error: null,
  }));
  const { client, show } = setup("/people/target");
  show();
  expect(
    await screen.findByRole("link", { name: "Back to directory" }),
  ).toHaveAttribute("href", "/courses");
  expect(await screen.findByText("Great course")).toBeVisible();
  expect(screen.queryByRole("button", { name: "Hide" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Publish again" })).toBeNull();

  fixture.roles.mockResolvedValue(["lecturer"]);
  await act(() =>
    client.invalidateQueries({ queryKey: ["user-roles", "viewer"] }),
  );
  await waitFor(() =>
    expect(
      screen.getByRole("link", { name: "Back to directory" }),
    ).toHaveAttribute("href", "/people"),
  );
});

it("renders the CV download button when authorized and passes document metadata to saveDownload", async () => {
  await i18n.changeLanguage("de");
  fixture.roles.mockResolvedValue(["client"]);
  fixture.download.mockResolvedValueOnce(undefined);
  fixture.rpc.mockImplementation(async (name: string) => ({
    data:
      name === "person_profile"
        ? {
            ...person,
            cv: {
              id: "cv-doc-1",
              current_version_id: "cv-ver-2",
              name: "Lecturer_CV.pdf",
            },
          }
        : [],
    error: null,
  }));
  setup("/people/target").show();
  const button = await screen.findByRole("button", {
    name: "Lebenslauf (CV) herunterladen",
  });
  fireEvent.click(button);
  await waitFor(() =>
    expect(fixture.download).toHaveBeenCalledExactlyOnceWith(
      "cv-doc-1",
      "Lecturer_CV.pdf",
      "cv-ver-2",
    ),
  );
});

it("hides the CV download button when cv is absent or null and shows an alert on failure", async () => {
  fixture.roles.mockResolvedValue(["client"]);
  fixture.rpc.mockImplementation(async (name: string) => ({
    data: name === "person_profile" ? { ...person, cv: null } : [],
    error: null,
  }));
  const first = setup("/people/target");
  first.show();
  await screen.findByText("Fictional profile");
  expect(screen.queryByRole("button", { name: "Download CV" })).toBeNull();
  cleanup();

  fixture.download.mockRejectedValueOnce(new Error("forbidden"));
  fixture.rpc.mockImplementation(async (name: string) => ({
    data:
      name === "person_profile"
        ? {
            ...person,
            cv: {
              id: "cv-doc-2",
              current_version_id: "cv-ver-3",
              name: "CV.pdf",
            },
          }
        : [],
    error: null,
  }));
  setup("/people/target").show();
  fireEvent.click(await screen.findByRole("button", { name: "Download CV" }));
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Could not download CV.",
  );
});
