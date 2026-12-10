import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { DateTime } from "luxon";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import i18n from "../../lib/i18n";
import "../accounting/i18n";
import {
  CompanySpendingChart,
  CompanySpendingDownload,
  CompanySpendingExports,
} from "./company-spending-chart";
import type { CompanyMonthlySpending } from "./commission-api";

const exportFixture = vi.hoisted(() => ({
  read: vi.fn(),
  download: vi.fn(),
  auth: vi.fn(),
  access: vi.fn(),
  memberships: vi.fn(),
  directory: vi.fn(),
}));
vi.mock("../accounts/api", () => ({
  accountMemberships: exportFixture.memberships,
}));
vi.mock("./commission-api", () => ({
  commissionAccessQuery: () => ({
    queryKey: ["commission-access"],
    queryFn: exportFixture.access,
  }),
  clientOrganisationsQuery: (actor: string, membershipIds?: string[]) => ({
    queryKey: ["client-organisations"],
    queryFn: () => exportFixture.directory(actor, membershipIds),
  }),
  readCompanyMonthlySpending: exportFixture.read,
}));
vi.mock("../../lib/csv", () => ({ downloadCsv: exportFixture.download }));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    auth: {
      getSession: exportFixture.auth,
    },
  }),
}));
beforeEach(async () => {
  await i18n.changeLanguage("en");
  exportFixture.read.mockReset();
  exportFixture.download.mockReset();
  exportFixture.access.mockReset().mockResolvedValue({
    can_request: true,
    can_manage_gross: true,
  });
  exportFixture.memberships
    .mockReset()
    .mockResolvedValue([{ organisation_id: "own" }]);
  exportFixture.directory.mockReset().mockResolvedValue([
    { id: "own", name: "Fictional Academy" },
    { id: "foreign", name: "Fictional staff-only company" },
  ]);
  exportFixture.auth.mockReset().mockResolvedValue({
    data: { session: { user: { id: "actor" } } },
    error: null,
  });
});
afterEach(async () => {
  cleanup();
  await i18n.changeLanguage("de");
});

it("renders twelve company-local months and separate original currencies", () => {
  const month = DateTime.now()
    .setZone("Europe/Berlin")
    .startOf("month")
    .toISODate()!;
  const rows: CompanyMonthlySpending[] = [
    {
      organisation_id: "own",
      organisation_name: "Fictional Academy",
      time_zone: "Europe/Berlin",
      currency: "EUR",
      month_start: month,
      gross_amount: 125.25,
      claim_count: 2,
    },
    {
      organisation_id: "own",
      organisation_name: "Fictional Academy",
      time_zone: "Europe/Berlin",
      currency: "AUD",
      month_start: month,
      gross_amount: 30,
      claim_count: 1,
    },
  ];
  render(
    <MemoryRouter>
      <CompanySpendingChart
        rows={rows}
        exportLink="/client/finance/exports#company-spending"
      />
    </MemoryRouter>,
  );
  expect(
    screen.getByRole("heading", { name: "Accepted assignment fees by month" }),
  ).toBeInTheDocument();
  expect(screen.getAllByRole("progressbar")).toHaveLength(24);
  expect(screen.getByText("2 accepted assignments")).toBeInTheDocument();
  expect(screen.getByText("1 accepted assignment")).toBeInTheDocument();
  expect(screen.getByText("Fictional Academy · EUR")).toBeInTheDocument();
  expect(screen.getByText("Fictional Academy · AUD")).toBeInTheDocument();
});

it("shows a truthful empty state without inventing a zero-cost assignment", () => {
  render(
    <MemoryRouter>
      <CompanySpendingChart
        rows={[]}
        exportLink="/client/finance/exports#company-spending"
      />
    </MemoryRouter>,
  );
  expect(
    screen.getByText("No accepted assignments with a known gross fee yet."),
  ).toBeInTheDocument();
  expect(screen.queryByRole("progressbar")).not.toBeInTheDocument();
});

it("keeps a company export link scoped and rejects an unlisted company on the export route", async () => {
  const client = new QueryClient();
  const ui = render(
    <MemoryRouter>
      <CompanySpendingChart
        rows={[]}
        exportLink="/client/finance/exports?company=own#company-spending"
      />
    </MemoryRouter>,
  );
  expect(screen.getByRole("link", { name: "Exports" })).toHaveAttribute(
    "href",
    "/client/finance/exports?company=own#company-spending",
  );
  ui.unmount();
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter
        initialEntries={["/client/finance/exports?company=foreign"]}
      >
        <CompanySpendingExports actor="actor" boundary={null} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "This company is unavailable for the spending export.",
  );
  expect(
    screen.queryByRole("button", { name: "Download fees as CSV" }),
  ).toBeNull();
  expect(
    screen.queryByRole("option", { name: "Fictional staff-only company" }),
  ).toBeNull();
  expect(exportFixture.directory).toHaveBeenCalledWith("actor", ["own"]);
  expect(exportFixture.read).not.toHaveBeenCalled();
});

it("keeps the active company CSV available with an additional platform finance role", async () => {
  const month = DateTime.now().setZone("Europe/Berlin").startOf("month");
  exportFixture.read.mockResolvedValue([
    {
      organisation_id: "own",
      organisation_name: "Fictional Academy",
      time_zone: "Europe/Berlin",
      currency: "EUR",
      month_start: month.toISODate()!,
      gross_amount: 125.25,
      claim_count: 2,
    },
  ]);
  const client = new QueryClient();
  client.setQueryData(["commission-access"], {
    can_request: true,
    can_manage_gross: true,
  });
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={["/client/finance/exports?company=own"]}>
        <CompanySpendingExports actor="actor" boundary={null} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  await userEvent.click(
    await screen.findByRole("button", { name: "Download fees as CSV" }),
  );
  expect(exportFixture.memberships).toHaveBeenCalledWith("actor");
  expect(exportFixture.directory).toHaveBeenCalledWith("actor", ["own"]);
  expect(exportFixture.read).toHaveBeenCalledWith(
    "own",
    expect.any(AbortSignal),
  );
  await waitFor(() =>
    expect(exportFixture.download).toHaveBeenCalledWith(
      "company-accepted-fees.csv",
      expect.arrayContaining([
        ["Fictional Academy", month.toFormat("yyyy-MM"), "EUR", 125.25],
      ]),
    ),
  );
});

it("exports fresh accepted fees with only scoped period and currency fields", async () => {
  const user = userEvent.setup();
  const current = DateTime.now().setZone("Europe/Berlin").startOf("month");
  const event: CompanyMonthlySpending = {
    organisation_id: "own",
    organisation_name: "Fictional Academy",
    time_zone: "Europe/Berlin",
    currency: "EUR",
    month_start: current.toISODate()!,
    gross_amount: 125.25,
    claim_count: 2,
  };
  exportFixture.read.mockResolvedValue([event]);
  render(
    <CompanySpendingDownload
      key="own"
      actor="actor"
      organisation="own"
      boundary={null}
    />,
  );
  await user.click(
    screen.getByRole("button", { name: "Download fees as CSV" }),
  );
  await waitFor(() => expect(exportFixture.download).toHaveBeenCalledTimes(1));
  expect(exportFixture.read).toHaveBeenCalledWith(
    "own",
    expect.any(AbortSignal),
  );
  expect(exportFixture.download).toHaveBeenCalledWith(
    "company-accepted-fees.csv",
    [
      ["Company", "Month", "Currency", "Confirmed assignment spend"],
      ["Fictional Academy", current.toFormat("yyyy-MM"), "EUR", 125.25],
    ],
  );
});

it("cancels the obsolete export when the selected company changes", async () => {
  const user = userEvent.setup();
  let complete!: (rows: CompanyMonthlySpending[]) => void;
  exportFixture.read.mockImplementation(
    () =>
      new Promise<CompanyMonthlySpending[]>((resolve) => {
        complete = resolve;
      }),
  );
  const view = render(
    <CompanySpendingDownload
      key="previous"
      actor="actor"
      organisation="previous"
      boundary={null}
    />,
  );
  await user.click(
    screen.getByRole("button", { name: "Download fees as CSV" }),
  );
  expect(exportFixture.read).toHaveBeenCalledWith(
    "previous",
    expect.any(AbortSignal),
  );
  const [, signal] = exportFixture.read.mock.calls[0]!;
  expect(signal.aborted).toBe(false);
  view.rerender(
    <CompanySpendingDownload
      key="current"
      actor="actor"
      organisation="current"
      boundary={null}
    />,
  );
  expect(signal.aborted).toBe(true);
  await act(async () => {
    complete([]);
  });
  expect(exportFixture.download).not.toHaveBeenCalled();
  expect(exportFixture.auth).not.toHaveBeenCalled();
  expect(
    screen.queryByText("No accepted assignments with a known gross fee yet."),
  ).toBeNull();
});
