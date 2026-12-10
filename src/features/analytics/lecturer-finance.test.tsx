/** Regression fixtures for access, on-demand reads and the current authenticated export. */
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
import userEvent from "@testing-library/user-event";
import { MemoryRouter, Outlet, Route, Routes } from "react-router-dom";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import {
  financeWorkspaceAccess,
  type FinanceWorkspaceOutlet,
} from "../../app/finance-access";
import i18n from "../../lib/i18n";
import { AnalyticsPage } from "./analytics";
import { LecturerFinanceExport } from "./lecturer-finance-export";
import type {
  StaffLecturerFinanceAssignmentPage,
  StaffLecturerFinanceReport,
} from "./lecturer-finance-schema";

const { rpc, getSession, saveBlob, setHeader } = vi.hoisted(() => ({
  rpc: vi.fn(),
  getSession: vi.fn(),
  saveBlob: vi.fn(),
  setHeader: vi.fn(),
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({ rpc, auth: { getSession } }),
}));
vi.mock("../../lib/blob-download", () => ({ saveBlob }));
vi.mock("../auth/auth-context", () => ({ useAuth: () => ({ session }) }));

const session = {
  user: { id: "fictional-finance-staff" },
  access_token: `header.${btoa(JSON.stringify({ session_id: "8cfbe4b9-770f-41ed-b339-86bfb558451e", aal: "aal1" }))}.fixture`,
};
const lecturer = {
  id: "fc81e80f-10ff-4a55-81ba-832903e495d2",
  display_name: "=Example Lecturer",
};
const euro = {
  currency: "EUR" as const,
  confirmed_fee: "300.00",
  invoiced: "150.00",
  paid: "-45.50",
  outstanding: "100.50",
  invoice_count: 1,
  gross: "750.00",
  platform: "450.00",
  missing_gross: 1,
};
const report: StaffLecturerFinanceReport = {
  lecturer,
  time_zone: "Europe/Berlin",
  can_gross: true,
  totals: {
    assignments: 2,
    sessions: 3,
    teaching_minutes: 120,
    currencies: [euro],
  },
  months: [
    {
      month: "2026-01-01",
      assignments: 2,
      sessions: 3,
      teaching_minutes: 120,
      currencies: [euro],
    },
  ],
};
const assignment = {
  claim_id: "8f6dd0bd-a652-4b79-9d6d-c11f7f1a2e47",
  job_id: "44fe7e33-4782-4c43-babf-60b86866d71e",
  title: "Fictional cloud course",
  starts_at: "2026-01-03T08:00:00Z",
  ends_at: "2026-02-20T13:00:00Z",
  sessions: 2,
  teaching_minutes: 150,
  state: "in_progress",
  currency: "EUR",
  confirmed_fee: "300.00",
  gross: "750.00",
  platform: "450.00",
  company_internal: false,
  fee_in_period: false,
} as const;
const internalAssignment = {
  ...assignment,
  claim_id: "4c9f408b-27a7-45ee-a006-d855bcef4a7c",
  job_id: null,
  title: "Fictional internal course",
  state: "upcoming",
  confirmed_fee: "0",
  gross: null,
  platform: null,
  company_internal: true,
} as const;
const assignmentPage: StaffLecturerFinanceAssignmentPage = {
  items: [assignment, internalAssignment],
  next_cursor: null,
  summary: {
    assignments: 2,
    upcoming: 1,
    in_progress: 1,
    completed: 0,
    currencies: [euro],
  },
};

/** Use the same abortable builder as the native client, for normal reads and session-pinned exports. */
function respond(data: unknown, error: unknown = null, status = 200) {
  const abortSignal = () => Promise.resolve({ data, error, status });
  setHeader.mockReturnValue({ abortSignal });
  return { abortSignal, setHeader };
}

function open(
  lecturerFinance: FinanceWorkspaceOutlet["lecturerFinance"],
  view = true,
  restoredNavigation?: unknown,
) {
  const query = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={query}>
      <MemoryRouter
        initialEntries={[
          {
            pathname: "/admin/finance/analytics",
            search: view ? "?view=lecturer" : "",
            state: restoredNavigation
              ? { lecturerFinance: restoredNavigation }
              : null,
          },
        ]}
      >
        <Routes>
          <Route
            element={
              <Outlet
                context={
                  {
                    financeExports: true,
                    lecturerFinance,
                  } satisfies FinanceWorkspaceOutlet
                }
              />
            }
          >
            <Route
              path="/admin/finance/analytics"
              element={<AnalyticsPage scope="staff" />}
            />
          </Route>
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return query;
}

function readBlob(blob: Blob) {
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = reject;
    reader.readAsText(blob);
  });
}

beforeEach(async () => {
  vi.resetAllMocks();
  await i18n.changeLanguage("en");
  getSession.mockResolvedValue({ data: { session }, error: null });
  rpc.mockImplementation((name: string) => {
    if (name === "staff_lecturer_finance_accounts") return respond([lecturer]);
    if (name === "staff_lecturer_finance_assignments")
      return respond(assignmentPage);
    return respond(report);
  });
  // Canvas drawing is covered by the browser run. Keep the report data and its accessible tables in this fixture.
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
  vi.stubGlobal(
    "ResizeObserver",
    class {
      observe() {}
      disconnect() {}
    },
  );
});

it.each([true, false])(
  "restores the applied account search only for the matching session (%s)",
  async (sameSession) => {
    open({ gross: false }, true, {
      actor: session.user.id,
      boundary: sameSession
        ? "8cfbe4b9-770f-41ed-b339-86bfb558451e:aal1"
        : "previous-session:aal1",
      lecturer: lecturer.id,
      search: "Example",
      from: "2026-01-01",
      through: "2026-01-31",
    });
    const search = await screen.findByRole("searchbox", {
      name: "Search lecturers",
    });
    expect(search).toHaveValue(sameSession ? "Example" : "");
    expect(rpc).toHaveBeenCalledWith("staff_lecturer_finance_accounts", {
      p_search: sameSession ? "Example" : "",
    });
    if (sameSession) {
      expect(
        await screen.findByRole("heading", { name: lecturer.display_name }),
      ).toBeVisible();
      expect(screen.getByLabelText("From")).toHaveValue("2026-01-01");
      expect(screen.getByLabelText("Through")).toHaveValue("2026-01-31");
    } else {
      expect(
        screen.getByRole("combobox", { name: "Lecturer account" }),
      ).toHaveValue("");
      expect(rpc).not.toHaveBeenCalledWith(
        "staff_lecturer_finance_report",
        expect.anything(),
      );
    }
  },
);

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

it("keeps the lecturer deep link behind the staff finance capability", () => {
  expect(
    financeWorkspaceAccess(["management"], ["jobs.manage"]).staff
      .lecturerFinance,
  ).toBe(false);
  expect(
    financeWorkspaceAccess(["client"], ["finance.manage"]).staff
      .lecturerFinance,
  ).toBe(false);
  expect(
    financeWorkspaceAccess(["admin"], ["finance.manage"]).staff.lecturerFinance,
  ).toBe(true);
  expect(
    financeWorkspaceAccess(["management"], ["finance.manage"]).staff
      .lecturerFinance,
  ).toBe(true);
  open(null);
  expect(
    screen.queryByRole("heading", { name: "Lecturer finances" }),
  ).toBeNull();
  expect(rpc).not.toHaveBeenCalled();
});

it("preserves the applied lecturer, search and dates after reconnecting", async () => {
  const online = vi.spyOn(navigator, "onLine", "get").mockReturnValue(true);
  const user = userEvent.setup();
  open({ gross: false });
  const search = await screen.findByRole("searchbox", {
    name: "Search lecturers",
  });
  await user.type(search, "Example");
  await user.click(screen.getByRole("button", { name: "Search" }));
  const picker = screen.getByRole("combobox", { name: "Lecturer account" });
  await within(picker).findByRole("option", { name: lecturer.display_name });

  await user.selectOptions(
    screen.getByRole("combobox", { name: "Reporting period" }),
    "custom",
  );
  await user.clear(screen.getByLabelText("From"));
  await user.type(screen.getByLabelText("From"), "2026-01-01");
  await user.clear(screen.getByLabelText("Through"));
  await user.type(screen.getByLabelText("Through"), "2026-01-31");
  await user.click(screen.getByRole("button", { name: "Apply dates" }));
  await user.selectOptions(picker, lecturer.id);
  await screen.findByRole("heading", { name: lecturer.display_name });

  online.mockReturnValue(false);
  fireEvent(window, new Event("offline"));
  expect(
    screen.queryByRole("heading", { name: lecturer.display_name }),
  ).toBeNull();
  expect(screen.queryByRole("button", { name: "Download CSV" })).toBeNull();

  online.mockReturnValue(true);
  fireEvent(window, new Event("online"));
  expect(
    await screen.findByRole("combobox", { name: "Lecturer account" }),
  ).toHaveValue(lecturer.id);
  expect(
    screen.getByRole("searchbox", { name: "Search lecturers" }),
  ).toHaveValue("Example");
  expect(screen.getByLabelText("From")).toHaveValue("2026-01-01");
  expect(screen.getByLabelText("Through")).toHaveValue("2026-01-31");
  expect(
    await screen.findByRole("heading", { name: lecturer.display_name }),
  ).toBeVisible();
});

it("keeps paged assignments named and linked only where authorized, and hides retained rows on loss of access", async () => {
  const cursor = { at: assignment.starts_at, claim_id: assignment.claim_id };
  let nextAttempts = 0;
  rpc.mockImplementation(
    (name: string, input: { p_after_claim_id?: string }) => {
      if (name === "staff_lecturer_finance_accounts")
        return respond([lecturer]);
      if (name !== "staff_lecturer_finance_assignments") return respond(report);
      if (!input.p_after_claim_id)
        return respond({
          ...assignmentPage,
          items: [assignment],
          next_cursor: cursor,
        });
      nextAttempts++;
      return nextAttempts === 1
        ? respond({
            items: [internalAssignment],
            summary: null,
            next_cursor: {
              at: internalAssignment.starts_at,
              claim_id: internalAssignment.claim_id,
            },
          })
        : respond(null, { code: "42501" }, 403);
    },
  );
  const user = userEvent.setup();
  open({ gross: false });
  const picker = await screen.findByRole("combobox", {
    name: "Lecturer account",
  });
  await within(picker).findByRole("option", { name: lecturer.display_name });
  expect(
    screen.getByRole("combobox", { name: "Reporting period" }),
  ).toHaveValue("around");
  await user.selectOptions(picker, lecturer.id);
  const section = within(
    await screen.findByRole("region", { name: "Assignments in this period" }),
  );
  expect(
    await section.findByRole("link", { name: assignment.title }),
  ).toHaveAttribute("href", `/jobs/${assignment.job_id}`);
  expect(
    section.getByText(
      "This fee is attributed to the first session, outside these dates.",
    ),
  ).toBeVisible();
  expect(section.getByText(/^Selected period · 2 sessions ·/)).toBeVisible();
  expect(section.queryByText("Recorded customer price")).toBeNull();
  expect(section.queryByText("Agreed platform share")).toBeNull();

  await user.click(
    section.getByRole("button", { name: "Load more assignments" }),
  );
  expect(await section.findByText(internalAssignment.title)).toBeVisible();
  expect(
    section.queryByRole("link", { name: internalAssignment.title }),
  ).toBeNull();
  expect(section.getByText("No billing in the portal")).toBeVisible();
  expect(rpc).toHaveBeenCalledWith(
    "staff_lecturer_finance_assignments",
    expect.objectContaining({
      p_lecturer_id: lecturer.id,
      p_after_at: cursor.at,
      p_after_claim_id: cursor.claim_id,
    }),
  );

  await user.click(
    section.getByRole("button", { name: "Load more assignments" }),
  );
  await waitFor(() => expect(screen.queryByText(assignment.title)).toBeNull());
  expect(screen.queryByText(internalAssignment.title)).toBeNull();
  expect(
    screen.queryByRole("heading", { name: lecturer.display_name }),
  ).toBeNull();
  expect(screen.queryByRole("button", { name: "Download CSV" })).toBeNull();
});

it("hides still-loaded assignment names after the monthly report denies access", async () => {
  let deny = false;
  rpc.mockImplementation((name: string) => {
    if (name === "staff_lecturer_finance_accounts") return respond([lecturer]);
    if (name === "staff_lecturer_finance_assignments")
      return respond(assignmentPage);
    return deny ? respond(null, { code: "42501" }, 403) : respond(report);
  });
  const query = open({ gross: true });
  const picker = await screen.findByRole("combobox", {
    name: "Lecturer account",
  });
  await within(picker).findByRole("option", { name: lecturer.display_name });
  await userEvent.selectOptions(picker, lecturer.id);
  expect(
    await screen.findByRole("link", { name: assignment.title }),
  ).toBeVisible();
  expect(
    await screen.findByRole("region", {
      name: "Teaching and assignment starts",
    }),
  ).toBeVisible();

  deny = true;
  await act(async () =>
    query.refetchQueries({
      queryKey: ["lecturer-finance", session.user.id, lecturer.id],
      // Keep the assignment query's successful pages cached to exercise cross-query denial.
      predicate: ({ queryKey }) => !queryKey.includes("assignments"),
    }),
  );
  await waitFor(() =>
    expect(screen.queryByRole("link", { name: assignment.title })).toBeNull(),
  );
  expect(screen.queryByRole("region", { name: "Amounts in EUR" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Download CSV" })).toBeNull();
  expect(picker).toHaveValue(lecturer.id);
});

it.each(["monthly", "assignments", "next page"])(
  "hides both gross projections when the %s request reports redaction",
  async (source) => {
    let redact = false;
    const net = { ...euro, gross: null, platform: null, missing_gross: null };
    rpc.mockImplementation(
      (name: string, input: { p_after_claim_id?: string }) => {
        if (name === "staff_lecturer_finance_accounts")
          return respond([lecturer]);
        if (name === "staff_lecturer_finance_assignments") {
          if (source === "next page")
            return respond(
              input.p_after_claim_id
                ? {
                    can_gross: false,
                    items: [internalAssignment],
                    summary: null,
                    next_cursor: null,
                  }
                : {
                    ...assignmentPage,
                    can_gross: true,
                    items: [assignment],
                    next_cursor: {
                      at: assignment.starts_at,
                      claim_id: assignment.claim_id,
                    },
                  },
            );
          return respond(
            redact && source === "assignments"
              ? {
                  ...assignmentPage,
                  items: [
                    { ...assignment, gross: null, platform: null },
                    internalAssignment,
                  ],
                  summary: { ...assignmentPage.summary, currencies: [net] },
                }
              : assignmentPage,
          );
        }
        return respond(
          redact && source === "monthly"
            ? {
                ...report,
                can_gross: false,
                totals: { ...report.totals, currencies: [net] },
                months: report.months.map((month) => ({
                  ...month,
                  currencies: [net],
                })),
              }
            : report,
        );
      },
    );
    const query = open({ gross: true });
    const picker = await screen.findByRole("combobox", {
      name: "Lecturer account",
    });
    await within(picker).findByRole("option", { name: lecturer.display_name });
    await userEvent.selectOptions(picker, lecturer.id);
    const assignments = within(
      await screen.findByRole("region", { name: "Assignments in this period" }),
    );
    const monthly = within(
      await screen.findByRole("region", { name: "Amounts in EUR" }),
    );
    expect(
      await assignments.findAllByText("Recorded customer price"),
    ).not.toHaveLength(0);
    expect(monthly.getByText("Recorded customer prices")).toBeVisible();

    redact = true;
    if (source === "next page") {
      await userEvent.click(
        assignments.getByRole("button", { name: "Load more assignments" }),
      );
      expect(
        await assignments.findByText(internalAssignment.title),
      ).toBeVisible();
    } else {
      await act(async () =>
        query.refetchQueries({
          queryKey: ["lecturer-finance", session.user.id, lecturer.id],
          predicate: ({ queryKey }) =>
            queryKey.includes("assignments") === (source === "assignments"),
        }),
      );
    }
    await waitFor(() => {
      expect(
        assignments.queryAllByText("Recorded customer price"),
      ).toHaveLength(0);
      expect(monthly.queryByText("Recorded customer prices")).toBeNull();
    });
    expect(
      assignments.getByRole("link", { name: assignment.title }),
    ).toBeVisible();
    expect(monthly.getByText("Amounts invoiced")).toBeVisible();
    expect(screen.getByRole("button", { name: "Download CSV" })).toBeEnabled();
  },
);

it.each([true, false])(
  "marks missing billable prices only with a current gross projection (%s)",
  async (grossProjection) => {
    rpc.mockImplementation((name: string) => {
      if (name === "staff_lecturer_finance_accounts")
        return respond([lecturer]);
      if (name === "staff_lecturer_finance_assignments")
        return respond({
          ...assignmentPage,
          items: [
            { ...assignment, gross: null, platform: null },
            internalAssignment,
          ],
          summary: {
            ...assignmentPage.summary,
            currencies: [
              {
                ...euro,
                gross: null,
                platform: null,
                missing_gross: grossProjection ? 1 : null,
              },
            ],
          },
        });
      return respond(report);
    });
    open({ gross: true });
    const picker = await screen.findByRole("combobox", {
      name: "Lecturer account",
    });
    await within(picker).findByRole("option", { name: lecturer.display_name });
    await userEvent.selectOptions(picker, lecturer.id);
    const section = within(
      await screen.findByRole("region", { name: "Assignments in this period" }),
    );
    await section.findByText(internalAssignment.title);
    expect(section.queryAllByText("Not recorded")).toHaveLength(
      grossProjection ? 2 : 0,
    );
  },
);

it("loads the chosen lecturer and inclusive date range, and exports only fresh authorised figures", async () => {
  const user = userEvent.setup();
  open({ gross: false });
  const picker = await screen.findByRole("combobox", {
    name: "Lecturer account",
  });
  await within(picker).findByRole("option", { name: lecturer.display_name });
  expect(rpc.mock.calls).toEqual([
    ["staff_lecturer_finance_accounts", { p_search: "" }],
  ]);

  await user.selectOptions(
    screen.getByRole("combobox", { name: "Reporting period" }),
    "custom",
  );
  await user.clear(screen.getByLabelText("From"));
  await user.type(screen.getByLabelText("From"), "2026-01-01");
  await user.clear(screen.getByLabelText("Through"));
  await user.type(screen.getByLabelText("Through"), "2026-01-31");
  await user.click(screen.getByRole("button", { name: "Apply dates" }));
  expect(rpc).toHaveBeenCalledTimes(1);

  await user.selectOptions(picker, lecturer.id);
  await screen.findByRole("heading", { name: lecturer.display_name });
  const selectedDates = {
    p_lecturer_id: lecturer.id,
    p_from: "2026-01-01",
    p_until: "2026-01-31",
  };
  expect(rpc).toHaveBeenCalledWith(
    "staff_lecturer_finance_report",
    selectedDates,
  );
  expect(rpc).toHaveBeenCalledWith(
    "staff_lecturer_finance_assignments",
    selectedDates,
  );
  expect(
    screen.getByRole("region", { name: "Amounts in EUR" }),
  ).toHaveTextContent("300.00");
  expect(screen.queryByText("Recorded customer prices")).toBeNull();

  await user.click(screen.getByRole("button", { name: "Download CSV" }));
  await waitFor(() => expect(saveBlob).toHaveBeenCalledTimes(1));
  expect(getSession).toHaveBeenCalledTimes(2);
  expect(rpc).toHaveBeenCalledTimes(5);
  expect(setHeader).toHaveBeenCalledWith(
    "Authorization",
    `Bearer ${session.access_token}`,
  );
  const csv = await readBlob(saveBlob.mock.calls[0][0]);
  expect(csv).toContain('"monthly_currency"');
  expect(csv).toContain('"-45.50"');
  expect(csv).toContain(`"'${lecturer.display_name}"`);
  expect(csv).toContain(assignment.title);
  expect(csv).not.toContain('"gross"');

  await user.click(screen.getByRole("button", { name: "Download JSON" }));
  await waitFor(() => expect(saveBlob).toHaveBeenCalledTimes(2));
  const json = JSON.parse(await readBlob(saveBlob.mock.calls[1][0]));
  expect(json.period).toEqual({ from: "2026-01-01", through: "2026-01-31" });
  expect(json.report.lecturer).toEqual(lecturer);
  expect(json.report.totals.currencies[0]).toMatchObject({
    paid: "-45.50",
    gross: null,
    platform: null,
  });
  expect(rpc).toHaveBeenCalledTimes(7);
});

it("aborts the old lecturer export when changing the report selection", async () => {
  const result = { data: report, error: null };
  let finish!: (value: typeof result) => void;
  const pending = new Promise<typeof result>((resolve) => {
    finish = resolve;
  });
  const abortSignal = vi.fn<(signal: AbortSignal) => typeof pending>(
    () => pending,
  );
  rpc.mockReturnValue({
    setHeader: setHeader.mockReturnValue(
      Object.assign(pending, { abortSignal }),
    ),
  });
  const query = new QueryClient();
  const selection = (from: string) => (
    <QueryClientProvider client={query}>
      <LecturerFinanceExport
        key={from}
        actor={session.user.id}
        boundary="8cfbe4b9-770f-41ed-b339-86bfb558451e:aal1"
        lecturer={lecturer.id}
        period={{ from, through: "2026-03-31" }}
        allowGross={false}
      />
    </QueryClientProvider>
  );
  const { rerender } = render(selection("2026-01-01"));
  await userEvent.click(screen.getByRole("button", { name: "Download JSON" }));
  await waitFor(() => expect(abortSignal).toHaveBeenCalledOnce());
  rerender(selection("2026-02-01"));
  expect(abortSignal.mock.calls.every(([signal]) => signal.aborted)).toBe(true);
  await act(async () => finish(result));
  expect(getSession).toHaveBeenCalledTimes(1);
  expect(saveBlob).not.toHaveBeenCalled();
  expect(screen.getByRole("button", { name: "Download JSON" })).toBeEnabled();
});
