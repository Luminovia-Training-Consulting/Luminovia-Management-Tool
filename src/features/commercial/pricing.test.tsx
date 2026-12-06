/** Verify role-specific default previews without granting gross detail to unauthorized actors. */
import { afterEach, expect, it, vi } from "vitest";
import { cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import i18n from "../../lib/i18n";
import type { Job } from "../../lib/types";
import { lifecycleQuery } from "../jobs/lifecycle-api";
import { JobPricingPanel, RoleFeePreview } from "./pricing";
import { trainingOfferCompensation } from "./training-commercial-api";
import {
  commissionAccessQuery,
  commissionReportJobQuery,
  offerPolicyQuery,
  type CommissionAccess,
  type CommissionRecord,
} from "./commission-api";

vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: "fictional-finance-actor" } } }),
}));
vi.mock("./training-commercial-api", async (load) => ({
  ...(await load<typeof import("./training-commercial-api")>()),
  trainingOfferCompensation: vi.fn(),
}));

const job: Job = {
  id: "fictional-job",
  title: "Fictional order",
  description: "",
  customer_name: "Fictional customer",
  delivery_type: "online",
  location: "",
  time_zone: "Europe/Berlin",
  status: "filled",
  amount: null,
  currency: "EUR",
  rate_unit: "fixed_total",
  total_amount: null,
  terms: "",
  terms_version: 1,
  requires_contract: false,
  claim_deadline: null,
  job_sessions: [],
  job_requirements: [],
};

function renderPrice(
  rows: CommissionRecord[],
  {
    fullFinance = true,
    scopedPricing = false,
    pricePolicy = null,
    jobOptions = {},
    grossBudget = null,
  }: {
    fullFinance?: boolean;
    scopedPricing?: boolean;
    pricePolicy?: {
      gross_amount: number;
      gross_total_amount: number;
      platform_percent_override: number;
    } | null;
    jobOptions?: Partial<Job>;
    grossBudget?: number | null;
  } = {},
) {
  const actor = "fictional-finance-actor";
  const client = new QueryClient({
    defaultOptions: { queries: { refetchOnMount: false, retry: false } },
  });
  client.setQueryData(commissionAccessQuery(actor).queryKey, {
    can_manage_gross: fullFinance,
    can_manage_own_course_pricing: scopedPricing,
    can_manage_client_memberships: fullFinance,
    can_request: fullFinance || scopedPricing,
  });
  client.setQueryData(commissionReportJobQuery(actor, job.id).queryKey, rows);
  client.setQueryData(offerPolicyQuery(actor, job.id).queryKey, pricePolicy);
  client.setQueryData(lifecycleQuery(actor, job.id).queryKey, {
    version: 1,
    can_manage: true,
    can_edit: false,
    can_duplicate: true,
    claims: [],
    gross_budget: grossBudget,
  });
  return render(
    <QueryClientProvider client={client}>
      <JobPricingPanel job={{ ...job, ...jobOptions }} openOnLink />
    </QueryClientProvider>,
  );
}

function fee(options: Partial<CommissionRecord> = {}): CommissionRecord {
  return {
    job_id: job.id,
    claim_id: "claim-a",
    organisation_id: "fictional-organisation",
    organisation_name: "Fictional customer",
    title: job.title,
    status: "filled",
    pricing_model: "commission",
    currency: "EUR",
    gross_amount: 702.01,
    gross_total_amount: 702.01,
    platform_percent: 36.06,
    platform_total_amount: 253.18,
    lecturer_net_amount: 448.83,
    lecturer_net_total_amount: 448.83,
    lecturer_id: "lecturer-a",
    lecturer_name: "Fictional lecturer A",
    accepted_at: "2026-12-01T10:00:00Z",
    ...options,
  };
}

afterEach(() => {
  cleanup();
  vi.mocked(trainingOfferCompensation).mockReset();
});

it("keeps pricing and its allowance disclosure visible when there are no configurable fees", async () => {
  await i18n.changeLanguage("de");
  vi.mocked(trainingOfferCompensation).mockResolvedValue(null);
  const user = userEvent.setup();
  renderPrice([fee()]);

  const pricing = screen.getByText("Auftragspreis & Aufteilung", {
    selector: "summary",
  });
  const allowances = await screen.findByText("Zuschläge und Zusatzhonorare", {
    selector: "summary",
  });
  expect(trainingOfferCompensation).not.toHaveBeenCalled();
  await user.click(allowances);
  expect(
    await screen.findByText(/Die Preise und Honorare stehen oben/),
  ).toBeVisible();
  expect(allowances.closest("details")).toHaveAttribute("open");
  expect(pricing.closest("details")).toHaveAttribute("open");
  expect(trainingOfferCompensation).toHaveBeenCalledWith(job.id, "read");
  await user.click(allowances);
  expect(allowances.closest("details")).not.toHaveAttribute("open");
});

it("shows distinct regular and senior lecturer defaults from the current offer policy", async () => {
  await i18n.changeLanguage("de");
  const access = {
    can_manage_gross: true,
    policy_configured: true,
    regular_lecturer_percent: 31,
    senior_lecturer_percent: 73,
  } as CommissionAccess;
  render(<RoleFeePreview gross={100} currency="EUR" access={access} />);

  expect(
    screen.getByRole("heading", {
      name: /Dozent:in – Standardanteil \(31\s*%\)/,
    }),
  ).toBeVisible();
  expect(
    screen.getByRole("heading", {
      name: /Senior-Dozent:in – Standardanteil \(73\s*%\)/,
    }),
  ).toBeVisible();
  expect(screen.getAllByRole("group")).toHaveLength(2);
  expect(
    screen.getByText(/angenommene Honorare bleiben unverändert/),
  ).toBeVisible();
});

it("shows one price split when both roles have the 50 percent fallback", async () => {
  await i18n.changeLanguage("en");
  const access = {
    can_manage_gross: true,
    policy_configured: false,
    regular_lecturer_percent: null,
    senior_lecturer_percent: null,
  } as CommissionAccess;
  render(<RoleFeePreview gross={200} currency="EUR" access={access} />);

  expect(
    screen.getByRole("heading", {
      name: /Lecturer and senior lecturer — default share \(50\s*%\)/,
    }),
  ).toBeVisible();
  expect(screen.getAllByRole("group")).toHaveLength(1);
});

it("does not render role percentages when gross-finance permission is absent", async () => {
  await i18n.changeLanguage("en");
  const access = {
    can_manage_gross: false,
    regular_lecturer_percent: 31,
    senior_lecturer_percent: 73,
  } as CommissionAccess;

  const { container } = render(
    <RoleFeePreview gross={100} currency="EUR" access={access} />,
  );
  expect(container).toBeEmptyDOMElement();
  expect(screen.queryByText(/default share/)).not.toBeInTheDocument();
});

it("keeps the quoted budget, exact confirmed totals and each lecturer's snapshot separate", async () => {
  await i18n.changeLanguage("en");
  // The two immutable position amounts differ from each other and the offer budget.
  renderPrice(
    [
      fee({
        claim_id: "claim-b",
        lecturer_id: "lecturer-b",
        lecturer_name: "Fictional lecturer B",
        gross_total_amount: 701.02,
        lecturer_net_total_amount: 386.06,
        platform_total_amount: 314.96,
      }),
      fee(),
    ],
    { jobOptions: { status: "published", capacity: 3 }, grossBudget: 2100 },
  );

  const budget = screen.getByText("Quoted gross budget");
  expect(within(budget).getByText("€2,100.00")).toBeVisible();
  const confirmed = screen.getByRole("group", {
    name: "Total fee for confirmed positions",
  });
  for (const value of ["€1,403.03", "€834.89", "€568.14"]) {
    expect(within(confirmed).getByText(value)).toBeVisible();
  }
  const first = screen
    .getByRole("heading", { name: "Fictional lecturer A" })
    .closest("section")!;
  const second = screen
    .getByRole("heading", { name: "Fictional lecturer B" })
    .closest("section")!;
  expect(within(first).getByText("Total fee per position")).toBeVisible();
  expect(within(first).getByText("€448.83")).toBeVisible();
  expect(within(second).getByText("€386.06")).toBeVisible();
  expect(
    screen.queryByRole("button", { name: "Edit fee split" }),
  ).not.toBeInTheDocument();
});

it("keeps confirmed amounts in their original currencies", async () => {
  await i18n.changeLanguage("en");
  renderPrice([
    fee(),
    fee({
      claim_id: "claim-b",
      lecturer_name: "Fictional lecturer B",
      currency: "CHF",
    }),
  ]);

  expect(screen.getByText("€702.01")).toBeVisible();
  expect(screen.getByText(/CHF\s*702\.01/)).toBeVisible();
  expect(
    screen.queryByRole("group", { name: "Total fee for confirmed positions" }),
  ).not.toBeInTheDocument();
});

it("shows the legacy net amount without fabricating a gross amount or platform split", async () => {
  await i18n.changeLanguage("de");
  renderPrice([
    fee({
      claim_id: null,
      pricing_model: "legacy_net",
      gross_amount: null,
      gross_total_amount: null,
      platform_total_amount: null,
      platform_percent: null,
      lecturer_net_total_amount: 480.25,
    }),
  ]);

  expect(screen.getByText(/480,25\s*€/)).toBeVisible();
  expect(
    screen.getByText(/Bestandsauftrag ohne hinterlegte Plattformaufteilung/),
  ).toBeVisible();
  expect(
    screen.queryByText("Voller Auftragspreis gesamt"),
  ).not.toBeInTheDocument();
  expect(screen.queryByText("Plattformanteil")).not.toBeInTheDocument();
});

it("shows an owner's permitted offer quote without exposing accepted snapshots or the finance budget", async () => {
  await i18n.changeLanguage("en");
  renderPrice([fee()], {
    fullFinance: false,
    scopedPricing: true,
    pricePolicy: {
      gross_amount: 100,
      gross_total_amount: 300,
      platform_percent_override: 40,
    },
    jobOptions: { capacity: 2 },
    grossBudget: 1000,
  });

  expect(screen.getByText("€300.00")).toBeVisible();
  expect(screen.getByText("€180.00")).toBeVisible();
  expect(screen.queryByText("€448.83")).not.toBeInTheDocument();
  expect(screen.queryByText("€1,000.00")).not.toBeInTheDocument();
  expect(screen.queryByText("Fictional lecturer A")).not.toBeInTheDocument();
});

it("keeps internal staffing outside the fee display even when finance rows were cached", async () => {
  await i18n.changeLanguage("en");
  const { container } = renderPrice([fee()], {
    jobOptions: { company_internal: true },
  });
  expect(container).toBeEmptyDOMElement();
});
