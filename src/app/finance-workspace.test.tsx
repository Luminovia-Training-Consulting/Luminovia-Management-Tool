import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  cleanup,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter, Route, Routes, useLocation } from "react-router-dom";
import { afterEach, expect, it, vi } from "vitest";
import { FinanceWorkspace, LegacyFinanceRoute } from "./finance-workspace";

const state = vi.hoisted(() => ({
  roles: ["client"],
  permissions: [] as string[],
  learningStaff: false,
  readCapability: vi.fn().mockResolvedValue(true),
  readLearning: vi.fn(),
}));
vi.mock("../features/auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: "fictional" } } }),
}));
vi.mock("../lib/supabase", () => ({
  db: () => ({
    rpc: () => ({
      abortSignal: async () => ({
        data: {
          edition: "internal",
          lms_available: await state.readCapability(),
        },
        error: null,
      }),
    }),
  }),
}));
vi.mock("../lib/queries", () => ({
  userRolesQuery: () => ({
    queryKey: ["roles"],
    queryFn: async () => state.roles,
  }),
  permissionsQuery: () => ({
    queryKey: ["permissions"],
    queryFn: async () => state.permissions,
  }),
}));
vi.mock("../features/analytics/learning-api", () => ({
  learningAnalyticsAccessQuery: () => ({
    queryKey: ["lms-access"],
    queryFn: async () => {
      state.readLearning();
      return {
        staff: state.learningStaff,
        personal: false,
        organisations: [],
      };
    },
  }),
}));
vi.mock("react-i18next", async (importOriginal) => ({
  ...(await importOriginal<typeof import("react-i18next")>()),
  useTranslation: () => ({ t: (key: string) => key }),
}));

afterEach(() => {
  cleanup();
  state.learningStaff = false;
  state.readCapability.mockReset().mockResolvedValue(true);
  state.readLearning.mockReset();
});

function AccountingFixture() {
  const company = useLocation().pathname.startsWith("/client/");
  const { search, hash } = useLocation();
  return (
    <h1>
      {company ? "Company invoices" : "Accounting"}
      {search}
      {hash}
    </h1>
  );
}

function open(path: string) {
  const client = new QueryClient();
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[path]}>
        <Routes>
          <Route path="/" element={<h1>Home</h1>} />
          <Route
            path="/finance"
            element={<FinanceWorkspace scope="personal" />}
          >
            <Route index element={<h1>Overview</h1>} />
            <Route path="exports" element={<h1>Personal exports</h1>} />
            <Route path="accounting" element={<AccountingFixture />} />
            <Route path="analytics" element={<h1>Analytics</h1>} />
          </Route>
          <Route
            path="/admin/finance"
            element={<FinanceWorkspace scope="staff" />}
          >
            <Route index element={<h1>Platform overview</h1>} />
            <Route path="exports" element={<h1>Platform exports</h1>} />
            <Route path="accounting" element={<AccountingFixture />} />
            <Route path="incoming" element={<h1>Company invoice review</h1>} />
            <Route path="analytics" element={<h1>Platform analytics</h1>} />
            <Route path="analytics/learning" element={<h1>LMS reports</h1>} />
          </Route>
          <Route
            path="/client/finance"
            element={<FinanceWorkspace scope="company" />}
          >
            <Route path="accounting" element={<AccountingFixture />} />
            <Route path="exports" element={<h1>Company exports</h1>} />
            <Route path="analytics" element={<h1>Company analytics</h1>} />
          </Route>
          <Route
            path="/accounting"
            element={<LegacyFinanceRoute to="/finance/accounting" />}
          />
          <Route
            path="/analytics"
            element={<LegacyFinanceRoute to="/finance/analytics" />}
          />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

it.each([
  { roles: ["management", "lecturer", "client"], heading: "Company analytics" },
  { roles: ["management", "lecturer"], heading: "Analytics" },
])(
  "honors a legacy company report link only for current company roles",
  async ({ roles, heading }) => {
    state.roles = roles;
    state.permissions = ["finance.manage"];
    open("/analytics?scope=company");
    expect(await screen.findByRole("heading", { name: heading })).toBeVisible();
  },
);

it("opens company invoices by default and keeps lecturer finance out of the company workspace", async () => {
  state.roles = ["client"];
  state.permissions = [];
  open("/finance");
  await screen.findByRole("heading", { name: "Company invoices" });
  expect(
    screen.queryByRole("link", { name: /^financeOverview(?: |$)/ }),
  ).toBeNull();
  expect(
    screen.getByRole("link", { name: /^analytics(?: |$)/ }),
  ).toHaveAttribute("href", "/client/finance/analytics");
});

it("keeps management tabs together and forwards query and fragment from legacy accounting links", async () => {
  state.roles = ["management"];
  state.permissions = ["finance.manage"];
  open("/accounting?invoice=example#payments");
  await screen.findByRole("heading", {
    name: "Accounting?invoice=example#payments",
  });
  expect(
    screen.getByRole("link", { name: /^financeOverview(?: |$)/ }),
  ).toHaveAttribute("href", "/admin/finance");
  expect(
    screen.getByRole("link", { name: /^financeAccounting(?: |$)/ }),
  ).toHaveAttribute("aria-current", "page");
  expect(screen.getByRole("link", { name: /^analytics(?: |$)/ })).toBeVisible();
  expect(
    screen.queryByRole("link", { name: "learningAnalytics:title" }),
  ).toBeNull();
});

it("opens company analytics for a client with an independent staff LMS grant", async () => {
  state.roles = ["management", "client"];
  state.permissions = ["courses.manage"];
  state.learningStaff = true;
  open("/finance/analytics");
  expect(
    await screen.findByRole("heading", { name: "Company analytics" }),
  ).toBeVisible();
  expect(
    screen.queryByRole("heading", { name: "Platform analytics" }),
  ).toBeNull();
});

it("keeps an authorised deep link while analytics waits for confirmed LMS availability", async () => {
  state.roles = ["management"];
  state.permissions = ["courses.manage"];
  state.learningStaff = true;
  let confirm!: (enabled: boolean) => void;
  state.readCapability.mockReturnValue(
    new Promise<boolean>((resolve) => {
      confirm = resolve;
    }),
  );
  open("/admin/finance/analytics/learning");
  await waitFor(() => expect(state.readCapability).toHaveBeenCalled());
  expect(screen.getByRole("status")).toBeVisible();
  expect(screen.queryByRole("heading", { name: "notFound" })).toBeNull();
  expect(state.readLearning).not.toHaveBeenCalled();
  await act(async () => confirm(true));
  expect(
    await screen.findByRole("heading", { name: "LMS reports" }),
  ).toBeVisible();
});

it("keeps finance analytics usable without requesting LMS permissions when it is off", async () => {
  state.roles = ["management"];
  state.permissions = ["finance.manage"];
  state.learningStaff = true;
  state.readCapability.mockResolvedValue(false);
  open("/admin/finance/analytics");
  expect(
    await screen.findByRole("heading", { name: "Platform analytics" }),
  ).toBeVisible();
  expect(
    screen.queryByRole("link", { name: "learningAnalytics:title" }),
  ).toBeNull();
  expect(state.readLearning).not.toHaveBeenCalled();
});

it("shows LMS analytics in the same navigation with its own selected state", async () => {
  state.roles = ["management"];
  state.permissions = ["finance.manage"];
  state.learningStaff = true;
  const user = userEvent.setup();
  open("/admin/finance/analytics");
  const nav = within(
    await screen.findByRole("navigation", { name: "platformFinance" }),
  );
  const analytics = nav.getByRole("link", { name: "analytics" });
  const learning = await nav.findByRole("link", {
    name: "learningAnalytics:title",
  });
  expect(analytics).toHaveAttribute("aria-current", "page");
  await user.click(learning);
  expect(
    await screen.findByRole("heading", { name: "LMS reports" }),
  ).toBeVisible();
  expect(learning).toHaveAttribute("aria-current", "page");
  expect(analytics).not.toHaveAttribute("aria-current");
  await user.click(analytics);
  expect(
    await screen.findByRole("heading", { name: "Platform analytics" }),
  ).toBeVisible();
});

it.each(["admin", "management"])(
  "lets a teaching %s switch between personal and platform finance",
  async (role) => {
    state.roles = [role, "lecturer"];
    state.permissions = ["finance.manage"];
    const user = userEvent.setup();
    open("/finance");
    await screen.findByRole("heading", { name: "Overview" });
    const personal = screen.getByRole("navigation", { name: "myFinance" });
    expect(
      within(personal).getByRole("link", { name: /^analytics(?: |$)/ }),
    ).toHaveAttribute("href", "/finance/analytics");
    expect(
      within(personal).getByRole("link", {
        name: /^financeAccounting(?: |$)/,
      }),
    ).toHaveAttribute("href", "/finance/accounting");

    const scopes = () =>
      screen.getByRole("navigation", { name: "financeScope" });
    expect(within(scopes()).getByText("financePersonalFees")).toHaveAttribute(
      "aria-current",
      "page",
    );
    await user.click(
      within(scopes()).getByRole("link", { name: "platformFinance" }),
    );
    await screen.findByRole("heading", { name: "Platform overview" });
    expect(
      within(scopes()).getByRole("link", { name: "platformFinance" }),
    ).toHaveAttribute("aria-current", "page");

    const platform = screen.getByRole("navigation", {
      name: "platformFinance",
    });
    expect(
      within(platform).getByRole("link", { name: /^analytics(?: |$)/ }),
    ).toHaveAttribute("href", "/admin/finance/analytics");
    await user.click(
      within(scopes()).getByRole("link", { name: "financePersonalFees" }),
    );
    expect(
      await screen.findByRole("heading", { name: "Overview" }),
    ).toBeVisible();
  },
);

it("offers narrow invoice review to management without broad Accounting", async () => {
  state.roles = ["management"];
  state.permissions = ["jobs.manage", "organisations.manage"];
  open("/admin/finance/incoming");
  expect(
    await screen.findByRole("heading", { name: "Company invoice review" }),
  ).toBeVisible();
  expect(
    screen.getByRole("link", { name: "financeIncomingInvoices" }),
  ).toHaveAttribute("aria-current", "page");
  expect(
    screen.queryByRole("link", { name: "financeAccounting" }),
  ).not.toBeInTheDocument();
});

it("opens the first permitted platform report for a dual-role manager with analytics access only", async () => {
  state.roles = ["management", "lecturer"];
  state.permissions = ["jobs.manage"];
  const user = userEvent.setup();
  open("/finance");
  const scopes = await screen.findByRole("navigation", {
    name: "financeScope",
  });
  const link = within(scopes).getByRole("link", { name: "platformFinance" });
  expect(link).toHaveAttribute("href", "/admin/finance/analytics");
  await user.click(link);
  expect(
    await screen.findByRole("heading", { name: "Platform analytics" }),
  ).toBeVisible();
  const staff = screen.getByRole("navigation", { name: "platformFinance" });
  expect(
    within(staff).queryByRole("link", { name: /^financeOverview(?: |$)/ }),
  ).toBeNull();
});

it("retains only personal links without live staff finance rights", async () => {
  state.roles = ["management", "lecturer"];
  state.permissions = ["courses.manage"];
  open("/finance");
  await screen.findByRole("heading", { name: "Overview" });
  expect(screen.queryByRole("navigation", { name: "financeScope" })).toBeNull();
  expect(screen.queryByRole("link", { name: "platformFinance" })).toBeNull();
});

it("links a dual-role course manager to LMS reports without showing financial sections", async () => {
  state.roles = ["management", "lecturer"];
  state.permissions = ["courses.manage"];
  state.learningStaff = true;
  const user = userEvent.setup();
  open("/finance");
  await screen.findByRole("heading", { name: "Overview" });
  const scopes = within(
    await screen.findByRole("navigation", { name: "financeScope" }),
  );
  const link = scopes.getByRole("link", { name: "financePlatformLearning" });
  expect(link).toHaveAttribute("href", "/admin/finance/analytics/learning");
  await user.click(link);
  expect(
    await screen.findByRole("heading", { name: "LMS reports" }),
  ).toBeVisible();
  expect(
    screen.getAllByRole("link", { name: "financePlatformLearning" }),
  ).toHaveLength(1);
  expect(screen.queryByRole("link", { name: "platformFinance" })).toBeNull();
  expect(
    screen.queryByRole("navigation", { name: "platformFinance" }),
  ).toBeNull();
  await user.click(screen.getByRole("link", { name: "financePersonalFees" }));
  expect(
    await screen.findByRole("heading", { name: "Overview" }),
  ).toBeVisible();
});

it("forwards management invoice-series bookmarks for dual-role users to the platform view", async () => {
  state.roles = ["management", "lecturer"];
  state.permissions = ["finance.manage"];
  open("/finance?series=fictional");
  await screen.findByRole("heading", { name: "Platform overview" });
  expect(
    screen.getByRole("link", { name: /^analytics(?: |$)/ }),
  ).toHaveAttribute("href", "/admin/finance/analytics");
});

it("keeps the staff workspace inaccessible to an ordinary lecturer", async () => {
  state.roles = ["lecturer"];
  state.permissions = [];
  open("/admin/finance/accounting");
  expect(
    await screen.findByRole("heading", { name: "notFound" }),
  ).toBeVisible();
  expect(screen.queryByRole("heading", { name: "Accounting" })).toBeNull();
});

it("keeps old personal invoice links out of the company finance view", async () => {
  state.roles = ["client"];
  state.permissions = [];
  open("/finance?claim=fictional");
  expect(await screen.findByRole("heading", { name: "Home" })).toBeVisible();
});

it.each([
  ["lecturer", [], "/finance/exports", "Personal exports"],
  ["client", [], "/client/finance/exports", "Company exports"],
  [
    "management",
    ["finance.manage"],
    "/admin/finance/exports",
    "Platform exports",
  ],
] as const)(
  "opens the export route for %s directly",
  async (role, permissions, path, heading) => {
    state.roles = [role];
    state.permissions = [...permissions];
    open(path);
    expect(await screen.findByRole("heading", { name: heading })).toBeVisible();
    expect(
      screen.getByRole("link", { name: "financeExports" }),
    ).toHaveAttribute("aria-current", "page");
  },
);
