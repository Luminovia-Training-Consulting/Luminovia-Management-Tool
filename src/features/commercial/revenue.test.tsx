/**
 * Regressions proving a missing gross-price capability triggers neither requests nor rendering
 * of private revenue data. Mocked capability projections do not establish native access
 * controls.
 */
import { afterEach, expect, it, vi } from "vitest";
import { cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import i18n from "../../lib/i18n";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import { RevenuePanel } from "./revenue";
import { commissionKeys, type CommissionRecord } from "./commission-api";

const { rpc, session, getSession, downloadCsv } = vi.hoisted(() => {
  const claims = Buffer.from(
    JSON.stringify({
      session_id: "8d656677-5494-4d08-8420-2124d51b0382",
      aal: "aal2",
    }),
  ).toString("base64url");
  return {
    rpc: vi.fn(),
    session: {
      user: { id: "lecturer" },
      access_token: `example.${claims}.signature`,
    },
    getSession: vi.fn(),
    downloadCsv: vi.fn(),
  };
});
vi.mock("../../lib/supabase", () => ({
  db: () => ({ rpc, auth: { getSession } }),
}));
vi.mock("./api", () => ({ downloadCsv }));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session }),
}));
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});
it("never renders or fetches gross report data for an actor without that capability", () => {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  client.setQueryData(commissionKeys.access("lecturer"), {
    can_manage_gross: false,
    can_request: false,
    can_manage_client_memberships: false,
  });
  client.setQueryData(
    [...commissionKeys.report("lecturer"), null],
    [{ title: "Confidential full contract fee", gross_total_amount: 2500 }],
  );
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <RevenuePanel />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  expect(
    screen.queryByText("Confidential full contract fee"),
  ).not.toBeInTheDocument();
  expect(screen.queryByText(/Plattformerlöse/)).not.toBeInTheDocument();
  expect(rpc).not.toHaveBeenCalled();
});

it("keeps the authorised overview report idle until its disclosure is opened", async () => {
  await i18n.changeLanguage("de");
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  client.setQueryData(commissionKeys.access("lecturer"), {
    can_manage_gross: true,
  });
  const request = {
    abortSignal: async () => ({ data: [], error: null }),
  };
  rpc.mockReturnValueOnce(request);
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <RevenuePanel />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  const control = screen.getByText("Auftragsvolumen & Plattformerlöse", {
    selector: "summary",
  });
  expect(rpc).not.toHaveBeenCalled();
  await userEvent.click(control);
  expect(
    await screen.findByRole("button", { name: "Aufteilung als CSV" }),
  ).toBeVisible();
  expect(rpc).toHaveBeenCalledExactlyOnceWith("commission_report_snapshot", {
    p_organisation_id: null,
  });
  client.clear();
});

it("limits rendered revenue, searches past the first batch and restarts the list after filtering", async () => {
  await i18n.changeLanguage("de");
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  client.setQueryData(commissionKeys.access("lecturer"), {
    can_manage_gross: true,
  });
  const rows: CommissionRecord[] = Array.from({ length: 25 }, (_, index) => ({
    job_id: `job-${index}`,
    claim_id: null,
    organisation_id: null,
    organisation_name: "Fictional academy",
    title: `Fictional course ${index + 1}`,
    status: "draft",
    pricing_model: "commission",
    currency: "EUR",
    gross_amount: 1500,
    gross_total_amount: 1500,
    platform_percent: 20,
    platform_total_amount: 300,
    lecturer_net_amount: 1200,
    lecturer_net_total_amount: 1200,
    lecturer_id: null,
    lecturer_name: null,
    accepted_at: null,
  }));
  rows[24] = {
    ...rows[24],
    claim_id: "claimed",
    lecturer_name: "Muster",
    lecturer_net_total_amount: 0,
    platform_total_amount: 1500,
    platform_percent: 100,
  };
  client.setQueryData([...commissionKeys.report("lecturer"), null], rows);
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <RevenuePanel />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  await userEvent.click(
    screen.getByText("Auftragsvolumen & Plattformerlöse", {
      selector: "summary",
    }),
  );
  const getList = () =>
    within(
      screen.getByRole("region", { name: "Auftragsvolumen & Plattformerlöse" }),
    );
  expect(getList().getAllByRole("row")).toHaveLength(13);
  await userEvent.click(
    getList().getByRole("button", { name: "Weitere Einträge laden" }),
  );
  expect(getList().getAllByRole("row")).toHaveLength(25);
  const search = screen.getByRole("searchbox", {
    name: "Aufträge, Unternehmen oder Dozierende suchen",
  });
  await userEvent.type(search, "25");
  expect(
    getList().getByRole("link", { name: "Fictional course 25" }),
  ).toBeVisible();
  expect(getList().getAllByRole("row")).toHaveLength(2);
  await userEvent.clear(search);
  expect(getList().getAllByRole("row")).toHaveLength(13);
  const scope = screen.getByLabelText("Besetzung");
  await userEvent.selectOptions(scope, "confirmed");
  expect(getList().getAllByRole("row")).toHaveLength(2);
  expect(screen.getByText("1 Übernahme")).toBeVisible();
  expect(
    screen.getByText("Plattformgewinn aus Übernahmen").nextElementSibling,
  ).toHaveTextContent("1.500,00");
  await userEvent.type(search, "  mustER ");
  expect(
    getList().getByRole("link", { name: "Fictional course 25" }),
  ).toBeVisible();
  await userEvent.click(
    screen.getByRole("button", { name: "Umsatzfilter zurücksetzen" }),
  );
  expect(scope).toHaveValue("all");
  await userEvent.selectOptions(scope, "unassigned");
  expect(screen.getByText("0 Übernahmen")).toBeVisible();
  expect(
    screen.getByText("Plattformgewinn aus Übernahmen").nextElementSibling,
  ).toHaveTextContent("0,00");
});

it("exports only fresh authorized figures even when the displayed report is cached", async () => {
  await i18n.changeLanguage("de");
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  client.setQueryData(commissionKeys.access("lecturer"), {
    can_manage_gross: true,
  });
  const old: CommissionRecord = {
    job_id: "fixture-revenue",
    claim_id: null,
    organisation_id: null,
    organisation_name: "Fictional Academy",
    title: "Fictional course",
    status: "draft",
    pricing_model: "commission",
    currency: "EUR",
    gross_amount: 100,
    gross_total_amount: 100,
    platform_percent: 25,
    platform_total_amount: 25,
    lecturer_net_amount: 75,
    lecturer_net_total_amount: 75,
    lecturer_id: null,
    lecturer_name: null,
    accepted_at: null,
  };
  client.setQueryData([...commissionKeys.report("lecturer"), null], [old]);
  getSession.mockResolvedValue({ data: { session }, error: null });
  const setHeader = vi.fn(() => request);
  const abortSignal = vi
    .fn()
    .mockResolvedValueOnce({ data: null, error: { code: "42501" } })
    .mockResolvedValueOnce({
      data: [
        { ...old, gross_total_amount: 120 },
        {
          ...old,
          claim_id: "other-claim",
          job_id: "other-job",
          gross_total_amount: 990,
        },
      ],
      error: null,
    });
  const request = {
    setHeader,
    abortSignal,
  };
  rpc.mockReturnValue(request);
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <RevenuePanel />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  await userEvent.click(
    screen.getByText("Auftragsvolumen & Plattformerlöse", {
      selector: "summary",
    }),
  );
  await userEvent.selectOptions(
    screen.getByLabelText("Besetzung"),
    "unassigned",
  );
  const exportButton = () =>
    screen.getByRole("button", { name: "Aufteilung als CSV" });
  await userEvent.click(exportButton());
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Die aktuelle Preisaufteilung konnte nicht exportiert werden.",
  );
  expect(downloadCsv).not.toHaveBeenCalled();
  await userEvent.click(exportButton());
  await screen.findByRole("button", { name: "Aufteilung als CSV" });
  expect(downloadCsv).toHaveBeenCalledExactlyOnceWith(
    "luminovia-platform-revenue.csv",
    expect.arrayContaining([expect.arrayContaining([120])]),
  );
  expect(downloadCsv.mock.calls[0][1]).toHaveLength(2);
  expect(setHeader.mock.calls).toEqual([
    ["Authorization", `Bearer ${session.access_token}`],
    ["Authorization", `Bearer ${session.access_token}`],
  ]);
  client.clear();
});
