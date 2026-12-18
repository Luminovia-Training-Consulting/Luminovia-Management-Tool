/**
 * Regressions for direct account changes, retained local state for the same actor and the public
 * Auth callback. Focused SDK/DOM fixtures do not replace the separate real
 * Auth/RLS/Storage/browser acceptance suite.
 */
import { afterEach, expect, it, vi } from "vitest";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  within,
  waitFor,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryRouter,
  RouterProvider,
  useLocation,
} from "react-router-dom";
import type { AuthChangeEvent, Session } from "@supabase/supabase-js";
import { AuthProvider } from "../features/auth/auth-context";
import { App, PortalUpdateProvider } from "./app";
import "../lib/i18n";

const state = vi.hoisted(() => ({
  actor: "actor-a",
  hasSession: true,
  initialPassword: false,
  lmsAvailable: true,
  roles: ["lecturer"],
  permissions: [] as string[],
  callback: null as
    null | ((event: AuthChangeEvent, session: Session | null) => void),
}));
vi.mock("../lib/supabase", () => ({
  isConfigured: true,
  supabase: {
    auth: {
      onAuthStateChange: (callback: typeof state.callback) => {
        state.callback = callback;
        return { data: { subscription: { unsubscribe: vi.fn() } } };
      },
      getSession: async () => ({
        data: {
          session: state.hasSession
            ? {
                user: {
                  id: state.actor,
                  email: `${state.actor}@example.invalid`,
                },
              }
            : null,
        },
        error: null,
      }),
    },
  },
  db: () => ({
    auth: {
      getSession: async () => ({
        data: {
          session: {
            user: { id: state.actor },
            access_token: `fictional-${state.actor}`,
          },
        },
        error: null,
      }),
      updateUser: async () => {
        state.initialPassword = false;
        return { error: null };
      },
    },
    rpc(name: string, args?: { p_lookup?: string; user?: string }) {
      const read = () => {
        switch (name) {
          case "portal_access":
            return true;
          case "get_my_permissions":
            return state.permissions;
          case "knowledge_access":
            return { can_author: !state.roles.includes("client") };
          case "session_directory":
            if (args?.user !== state.actor) throw new Error("unexpected actor");
            if (args.p_lookup === "roles") return [...state.roles];
            if (args.p_lookup === "profile")
              return {
                id: state.actor,
                active: true,
                display_name: "Fictional User",
                time_zone: "Europe/Berlin",
              };
            throw new Error("unexpected session directory lookup");
          default:
            return [];
        }
      };
      return Object.assign(
        Promise.resolve({
          data: read(),
          error:
            name === "portal_access" && state.initialPassword
              ? { code: "PT428" }
              : null,
        }),
        {
          abortSignal(signal: AbortSignal) {
            signal.throwIfAborted();
            return this;
          },
          setHeader() {
            return this;
          },
        },
      );
    },
  }),
}));
vi.mock("../features/learning/platform-lms-access", () => ({
  useInternalLmsAvailability: () => state.lmsAvailable,
  useInternalLmsAvailabilityQuery: () => ({
    data: state.lmsAvailable,
    isPending: false,
    isError: false,
  }),
}));
vi.mock("../features/auth/password-api", () => ({
  saveNativePassword: async () => {
    state.initialPassword = false;
  },
}));
vi.mock("virtual:pwa-register/react", () => ({
  useRegisterSW: () => ({
    needRefresh: [false, vi.fn()],
    updateServiceWorker: vi.fn(),
  }),
}));
vi.mock("../features/profile/avatar", () => ({
  Avatar: () => <span>Avatar</span>,
}));
vi.mock("../features/dashboard/dashboard", () => ({
  Dashboard: () => <p>Fictional workspace</p>,
}));
const { accountPage } = vi.hoisted(() => ({ accountPage: vi.fn() }));
const { enquiriesPage } = vi.hoisted(() => ({
  enquiriesPage: vi.fn(),
}));
const { deliveryPage, reviewPage } = vi.hoisted(() => ({
  deliveryPage: vi.fn(),
  reviewPage: vi.fn(),
}));
const { courseWorkspaceModule } = vi.hoisted(() => ({
  courseWorkspaceModule: vi.fn(),
}));
vi.mock("../features/learning/learning", () => {
  courseWorkspaceModule();
  return { CourseWorkspacePage: () => <h1>Fictional LMS course workspace</h1> };
});
vi.mock("../features/changes/delivery", () => ({
  DeliveryPage: () => {
    deliveryPage();
    return <h1>Fictional course delivery</h1>;
  },
}));
vi.mock("../features/people/reviews", () => ({
  MyCourseReviews: () => {
    reviewPage();
    return <h1>Fictional course reviews</h1>;
  },
}));
vi.mock("../features/readiness/readiness", () => ({
  CourseReadinessPage: () => <h1>Fictional course readiness</h1>,
}));
vi.mock("../features/learning/course-hub", () => ({
  LearningHubPage: () => <h1>Fictional learner workspace</h1>,
}));
vi.mock("../features/accounts/accounts", () => ({
  AccountsPage: () => {
    accountPage();
    return <h1>Fictional account administration</h1>;
  },
}));
vi.mock("../features/enquiries/enquiries", () => ({
  EnquiriesPage: () => {
    enquiriesPage();
    return <h1>Fictional management enquiries</h1>;
  },
}));
vi.mock("../features/auth/callback", async () => {
  const { useState } = await import("react");
  const { useAuth } = await import("../features/auth/auth-context");
  return {
    AuthCallback: () => {
      useAuth();
      const [draft, setDraft] = useState("");
      return (
        <input
          aria-label="Public callback state"
          value={draft}
          onChange={(event) => setDraft(event.target.value)}
        />
      );
    },
  };
});
const readinessCourse = "dffefeaf-b4a2-41da-9dc1-51380fc0390d";
const clients: QueryClient[] = [];
afterEach(() => {
  cleanup();
  clients.splice(0).forEach((client) => client.clear());
  vi.unstubAllGlobals();
  state.actor = "actor-a";
  state.hasSession = true;
  state.initialPassword = false;
  state.lmsAvailable = true;
  state.roles = ["lecturer"];
  state.permissions = [];
  state.callback = null;
  accountPage.mockClear();
  enquiriesPage.mockClear();
  deliveryPage.mockClear();
  reviewPage.mockClear();
});

/** Observe the Router URL without exposing it in the real recovery page. */
function CurrentLocation() {
  const { pathname, search, hash } = useLocation();
  return (
    <output aria-label="Current location">{pathname + search + hash}</output>
  );
}

/** Render the subject with local provider/router fixtures and an isolated QueryClient. */
function setup(path = "/") {
  vi.stubGlobal(
    "matchMedia",
    vi.fn(() => ({
      matches: false,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    })),
  );
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  clients.push(client);
  const router = createMemoryRouter(
    [
      {
        path: "*",
        element: (
          <>
            <CurrentLocation />
            <AuthProvider>
              <App />
            </AuthProvider>
          </>
        ),
      },
    ],
    { initialEntries: [path] },
  );
  render(
    <PortalUpdateProvider>
      <QueryClientProvider client={client}>
        <RouterProvider router={router} />
      </QueryClientProvider>
    </PortalUpdateProvider>,
  );
  return client;
}

/** Emit the native Auth event fixture and wait for the resulting React state updates. */
async function sessionEvent(event: AuthChangeEvent, actor: string) {
  await act(async () => {
    state.actor = actor;
    state.callback!(event, {
      user: { id: actor, email: `${actor}@example.invalid` },
      access_token: `fictional-${actor}`,
    } as Session);
  });
}

it("clears real Shell local search state when a native Auth event changes actor without sign-out", async () => {
  const client = setup();
  await screen.findByText("Fictional workspace", {}, { timeout: 5000 });
  const search = screen
    .getByRole("banner")
    .querySelector<HTMLInputElement>("#portal-global-search")!;
  fireEvent.change(search, {
    target: { value: "Private actor A search draft" },
  });
  expect(search).toHaveValue("Private actor A search draft");
  client.setQueryData(
    ["private", "actor-a"],
    "Previously authorised private query",
  );
  await sessionEvent("SIGNED_IN", "actor-b");
  await screen.findByText("Fictional workspace", {}, { timeout: 5000 });
  expect(client.getQueryData(["private", "actor-a"])).toBeUndefined();
  expect(document.querySelector("#portal-global-search")).toHaveValue("");
}, 15000);
it("preserves protected local drafts on same-actor token refresh and rerenders", async () => {
  setup();
  await screen.findByText("Fictional workspace", {}, { timeout: 5000 });
  const search = screen
    .getByRole("banner")
    .querySelector<HTMLInputElement>("#portal-global-search")!;
  fireEvent.change(search, { target: { value: "Same actor draft" } });
  await sessionEvent("TOKEN_REFRESHED", "actor-a");
  expect(
    (await screen.findByRole("banner")).querySelector("#portal-global-search"),
  ).toHaveValue("Same actor draft");
});
it("keeps the public invitation/recovery callback mounted when Auth establishes another actor", async () => {
  setup("/auth/callback");
  const input = await screen.findByLabelText("Public callback state");
  fireEvent.change(input, {
    target: { value: "Pending native callback continuation" },
  });
  await waitFor(() => expect(state.callback).not.toBeNull());
  await sessionEvent("SIGNED_IN", "actor-b");
  expect(screen.getByLabelText("Public callback state")).toHaveValue(
    "Pending native callback continuation",
  );
});

it("does not import a course workspace from a deep link while LMS is disabled", async () => {
  state.lmsAvailable = false;
  const url = `/courses/${readinessCourse}/workspace#course-materials`;
  setup(url);
  expect(
    await screen.findByRole("heading", {
      name: /Diese Seite wurde nicht gefunden|This page could not be found/,
    }),
  ).toBeVisible();
  expect(screen.getByLabelText("Current location")).toHaveTextContent(url);
  expect(courseWorkspaceModule).not.toHaveBeenCalled();

  cleanup();
  state.lmsAvailable = true;
  setup(url);
  expect(
    await screen.findByRole("heading", {
      name: "Fictional LMS course workspace",
    }),
  ).toBeVisible();
  expect(courseWorkspaceModule).toHaveBeenCalledOnce();
});

it.each([
  {
    role: "management",
    permissions: ["organisations.manage"],
    heading: /Fictional management enquiries/,
  },
  {
    role: "lecturer",
    heading: /Diese Seite wurde nicht gefunden|This page could not be found/,
  },
])(
  "returns a signed-out $role to the exact enquiry route with their current access",
  async ({ role, permissions = [], heading }) => {
    const enquiry = "92b94a28-edd9-4933-bfd3-f4fd9de9643c";
    const path = `/enquiries/${enquiry}`;
    state.hasSession = false;
    state.roles = [role];
    state.permissions = permissions;
    setup(path);
    await waitFor(() =>
      expect(screen.getByLabelText("Current location")).toHaveTextContent(
        "/login",
      ),
    );
    expect(enquiriesPage).not.toHaveBeenCalled();
    await sessionEvent("SIGNED_IN", "actor-b");
    expect(await screen.findByRole("heading", { name: heading })).toBeVisible();
    expect(screen.getByLabelText("Current location")).toHaveTextContent(path);
  },
);

it.each([`/jobs/${readinessCourse}`, "/notifications"])(
  "resumes the exact signed-out notification destination %s",
  async (path) => {
    state.hasSession = false;
    setup(path);
    await waitFor(() =>
      expect(screen.getByLabelText("Current location").textContent).toBe(
        "/login",
      ),
    );
    await sessionEvent("SIGNED_IN", "actor-b");
    await waitFor(() =>
      expect(screen.getByLabelText("Current location").textContent).toBe(path),
    );
  },
);

it("opens the exact protected link only after completing a required password setup", async () => {
  const path = `/enquiries/${readinessCourse}`;
  state.hasSession = false;
  state.initialPassword = true;
  state.roles = ["management"];
  state.permissions = ["organisations.manage"];
  setup(path);
  await waitFor(() =>
    expect(screen.getByLabelText("Current location").textContent).toBe(
      "/login",
    ),
  );
  await sessionEvent("SIGNED_IN", "actor-b");
  const password = await screen.findByLabelText(
    /^(Neues Passwort|New password)$/,
  );
  expect(enquiriesPage).not.toHaveBeenCalled();
  expect(screen.getByLabelText("Current location").textContent).toBe(path);

  const user = userEvent.setup();
  await user.type(password, "Fictional!Pass427");
  await user.click(
    screen.getByRole("button", { name: /^(Passwort festlegen|Set password)$/ }),
  );
  expect(
    await screen.findByRole("heading", {
      name: "Fictional management enquiries",
    }),
  ).toBeVisible();
  expect(screen.getByLabelText("Current location").textContent).toBe(path);
});

it("keeps the default sign-in destination for an invalid order link", async () => {
  state.hasSession = false;
  setup("/client?request=//foreign.example.invalid");
  await waitFor(() =>
    expect(screen.getByLabelText("Current location")).toHaveTextContent(
      "/login",
    ),
  );
  await sessionEvent("SIGNED_IN", "actor-b");
  expect(await screen.findByText("Fictional workspace")).toBeVisible();
  expect(screen.getByLabelText("Current location").textContent).toBe("/");
});

it.each([
  ["lecturer", "/admin"],
  ["lecturer", "/admin/accounts"],
  ["lecturer", "/control-center"],
  ["lecturer", "/clients"],
  ["lecturer", "/client/finance/accounting"],
  ["client", "/ADMIN/ACCOUNTS/"],
  ["client", "/a%64min/accounts"],
  ["client", "/reset"],
  ["management", "/admin/accounts"],
  ["management", "/admin/mail"],
  ["management", "/admin/white-label"],
  ["management", "/admin/reset"],
  ["client", "/chats/forum"],
  ["client", "/enquiries"],
  ["client", "/ENQUIRIES/fictional/"],
  ["client", `/readiness/${readinessCourse}`],
  ["client", "/learning"],
  ["lecturer", "/enquiries"],
  ["lecturer", "/learning?view=results"],
  ["lecturer", "/learning?view=programmes"],
  ["lecturer", "/my-reviews"],
  ["management", "/delivery?session=2c7584ea-4b73-49a1-91a6-f0c2b70e2804"],
  ["management", "/my-reviews"],
  ["lecturer", "/missing-page?private=example"],
])(
  "shows the same actionable 404 at the original URL for %s on %s",
  async (role, path) => {
    state.roles = [role];
    setup(path);
    const heading = await screen.findByRole(
      "heading",
      {
        name: /Diese Seite wurde nicht gefunden|This page could not be found/,
      },
      { timeout: 5000 },
    );
    await waitFor(() => expect(heading).toHaveFocus());
    expect(screen.getByLabelText("Current location")).toHaveTextContent(path);
    expect(
      within(screen.getByRole("main")).getByRole("link", {
        name: /Zur Übersicht|Go to overview/,
      }),
    ).toHaveAttribute("href", "/");
    expect(
      screen.getByRole("link", { name: /Hilfe öffnen|Open help/ }),
    ).toHaveAttribute("href", "/help?topic=troubleshooting");
    expect(accountPage).not.toHaveBeenCalled();
    expect(enquiriesPage).not.toHaveBeenCalled();
    expect(deliveryPage).not.toHaveBeenCalled();
    expect(reviewPage).not.toHaveBeenCalled();
    expect(
      screen.queryByRole("heading", { name: /^(Verwaltung|Administration)$/ }),
    ).not.toBeInTheDocument();
  },
  10000,
);

it.each([
  ["management", "/enquiries", "Fictional management enquiries"],
  ["lecturer", "/readiness", "Fictional course readiness"],
  ["senior_lecturer", "/readiness", "Fictional course readiness"],
  ["lecturer", `/readiness/${readinessCourse}`, "Fictional course readiness"],
  [
    "senior_lecturer",
    `/readiness/${readinessCourse}`,
    "Fictional course readiness",
  ],
  ["participant", "/learning", "Fictional learner workspace"],
  ["lecturer", "/delivery", "Fictional course delivery"],
  ["client", "/delivery", "Fictional course delivery"],
  ["client", "/my-reviews", "Fictional course reviews"],
  ["participant", "/my-reviews", "Fictional course reviews"],
])("mounts %s access to %s when authorized", async (role, path, heading) => {
  state.roles = [role];
  if (role === "management") state.permissions = ["organisations.manage"];
  setup(path);
  expect(await screen.findByRole("heading", { name: heading })).toBeVisible();
});

it.each([
  ["client", "/client"],
  ["lecturer", "/client"],
  ["management", "/client"],
  ["client", "/changes"],
  ["client", `/changes/${readinessCourse}`],
  ["lecturer", "/changes"],
  ["lecturer", `/changes/${readinessCourse}`],
])(
  "redirects %s from %s to / without mounting removed or restricted views",
  async (role, path) => {
    state.roles = [role];
    state.permissions = ["finance.gross.read"];
    setup(path);
    expect(await screen.findByText("Fictional workspace")).toBeVisible();
    expect(screen.getByLabelText("Current location")).toHaveTextContent(/^\/$/);
  },
);

it.each(["/learning", "/learning?view=results"])(
  "does not open the participant view %s for course managers",
  async (path) => {
    state.roles = ["management"];
    state.permissions = ["courses.manage"];
    setup(path);
    expect(
      await screen.findByRole("heading", {
        name: /Diese Seite wurde nicht gefunden|This page could not be found/,
      }),
    ).toBeVisible();
    expect(screen.queryByText("Fictional learner workspace")).toBeNull();
  },
);

it("allows materials for course managers only while their permission remains active", async () => {
  state.roles = ["management"];
  state.permissions = ["courses.manage"];
  const client = setup("/learning?view=materials");
  expect(
    await screen.findByRole(
      "heading",
      { name: "Fictional learner workspace" },
      { timeout: 5000 },
    ),
  ).toBeVisible();
  act(() => client.setQueryData(["permissions", "actor-a"], []));
  expect(
    await screen.findByRole("heading", {
      name: /Diese Seite wurde nicht gefunden|This page could not be found/,
    }),
  ).toBeVisible();
  expect(screen.queryByText("Fictional learner workspace")).toBeNull();
});

it.each(["lecturer", "senior_lecturer"])(
  "opens course navigation and legacy course links for %s using the real portal router",
  async (role) => {
    const user = userEvent.setup();
    state.roles = [role];
    setup("/learning");
    expect(
      await screen.findByRole(
        "heading",
        { name: "Meine Kurse" },
        { timeout: 10000 },
      ),
    ).toBeVisible();
    expect(screen.getByLabelText("Current location")).toHaveTextContent(
      /^\/courses$/,
    );

    const hub = () =>
      within(screen.getByRole("navigation", { name: "Kursbereiche" }));
    await user.click(hub().getByRole("button", { name: /^Kursbereitschaft/ }));
    expect(
      await screen.findByRole("heading", {
        name: "Fictional course readiness",
      }),
    ).toBeVisible();
    expect(
      hub().queryByText("Klassenbuch", { exact: true }),
    ).not.toBeInTheDocument();
    const sidebar = within(screen.getByRole("complementary", { name: "Menü" }));
    await user.click(sidebar.getByRole("link", { name: "LMS" }));
    const lms = within(
      await screen.findByRole("navigation", { name: "LMS-Bereiche" }),
    );
    expect(lms.getByRole("link", { name: "Kurse" })).toHaveAttribute(
      "aria-current",
      "page",
    );
    expect(lms.queryByRole("link", { name: "Klassenbuch" })).toBeNull();
    expect(screen.getByLabelText("Current location")).toHaveTextContent(
      /^\/lms$/,
    );
    await user.click(sidebar.getByRole("link", { name: "Meine Kurse" }));
    expect(
      await screen.findByRole(
        "heading",
        { name: "Meine Kurse" },
        { timeout: 10000 },
      ),
    ).toBeVisible();
    await user.click(screen.getByRole("link", { name: "Kursmaterialien" }));
    expect(
      await screen.findByRole("heading", {
        name: "Fictional learner workspace",
      }),
    ).toBeVisible();
    expect(screen.getByLabelText("Current location")).toHaveTextContent(
      /^\/learning\?view=materials$/,
    );
  },
  20000,
);

it("unmounts the programme view when a course manager loses permission", async () => {
  state.roles = ["management"];
  state.permissions = ["courses.manage"];
  const client = setup("/learning?view=programmes");
  expect(
    await screen.findByRole(
      "heading",
      { name: "Fictional learner workspace" },
      { timeout: 4000 },
    ),
  ).toBeVisible();
  act(() => client.setQueryData(["permissions", "actor-a"], []));
  expect(
    await screen.findByRole("heading", {
      name: /Diese Seite wurde nicht gefunden|This page could not be found/,
    }),
  ).toBeVisible();
  expect(screen.queryByText("Fictional learner workspace")).toBeNull();
});

it("keeps legacy participant review URLs and connects reviews to the LMS catalogue", async () => {
  state.roles = ["participant"];
  setup("/courses?section=reviews");
  await screen.findByRole(
    "heading",
    { name: "Fictional course reviews" },
    { timeout: 5000 },
  );
  expect(screen.getByLabelText("Current location")).toHaveTextContent(
    /^\/my-reviews$/,
  );
  const sections = within(
    screen.getByRole("navigation", { name: "LMS-Bereiche" }),
  );
  const reviews = sections.getByRole("link", { name: "Dozent:innen bewerten" });
  expect(reviews).toHaveAttribute("href", "/lms?view=reviews");
  expect(reviews).toHaveAttribute("aria-current", "page");
  await userEvent.click(reviews);
  expect(
    screen.getByRole("heading", { name: "Fictional course reviews" }),
  ).toBeVisible();
  const catalogue = sections.getByRole("link", { name: "Kurse" });
  expect(catalogue).toHaveAttribute("href", "/lms");
  await userEvent.click(catalogue);
  expect(await screen.findByRole("heading", { name: "LMS" })).toBeVisible();
  expect(screen.getByLabelText("Current location")).toHaveTextContent(
    /^\/lms$/,
  );
});

it("opens the previous class-log tab as a direct link and preserves its selected record", async () => {
  const record = "2c7584ea-4b73-49a1-91a6-f0c2b70e2804";
  setup(`/courses?section=delivery&session=${record}`);
  expect(
    await screen.findByRole(
      "heading",
      { name: "Fictional course delivery" },
      { timeout: 5000 },
    ),
  ).toBeVisible();
  expect(screen.getByLabelText("Current location")).toHaveTextContent(
    `/delivery?session=${record}`,
  );
});

it("preserves course review access through an independently assigned learner role", async () => {
  state.roles = ["lecturer", "participant"];
  setup("/my-reviews");
  expect(
    await screen.findByRole("heading", { name: "Fictional course reviews" }),
  ).toBeVisible();
});

it.each([
  ["courses.manage", "/delivery"],
  ["courses.manage", "/delivery?view=evidence"],
  ["finance.manage", "/delivery?view=evidence"],
])(
  "unmounts %s access to %s when the delegated grant is removed",
  async (permission, url) => {
    state.roles = ["management"];
    state.permissions = [permission];
    const client = setup(url);
    expect(
      await screen.findByRole("heading", { name: "Fictional course delivery" }),
    ).toBeVisible();
    act(() => client.setQueryData(["permissions", "actor-a"], []));
    expect(
      await screen.findByRole("heading", {
        name: /Diese Seite wurde nicht gefunden|This page could not be found/,
      }),
    ).toBeVisible();
    expect(
      screen.queryByRole("heading", { name: "Fictional course delivery" }),
    ).not.toBeInTheDocument();
  },
);

it("keeps the class log outside a finance-only delegated grant", async () => {
  state.roles = ["management"];
  state.permissions = ["finance.manage"];
  setup("/delivery");
  expect(
    await screen.findByRole("heading", {
      name: /Diese Seite wurde nicht gefunden|This page could not be found/,
    }),
  ).toBeVisible();
  expect(deliveryPage).not.toHaveBeenCalled();
});

it("allows the authorized administration destination and unmounts it when its permission is lost", async () => {
  state.roles = ["management"];
  state.permissions = ["users.manage", "jobs.manage"];
  const client = setup("/admin/accounts");
  expect(
    await screen.findByRole("heading", {
      name: "Fictional account administration",
    }),
  ).toBeVisible();
  act(() => client.setQueryData(["permissions", "actor-a"], ["jobs.manage"]));
  expect(
    await screen.findByRole("heading", {
      name: /Diese Seite wurde nicht gefunden|This page could not be found/,
    }),
  ).toBeVisible();
  expect(
    screen.queryByRole("heading", { name: "Fictional account administration" }),
  ).not.toBeInTheDocument();
});
