/** Verify authorized previews, fee edits and the privacy of confirmed snapshots. */
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import {
  cleanup,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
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

const rpc = vi.hoisted(() => vi.fn());
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc }) }));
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
    canEdit = false,
  }: {
    fullFinance?: boolean;
    scopedPricing?: boolean;
    pricePolicy?: {
      gross_amount: number;
      gross_total_amount: number;
      platform_percent_override: number | null;
      platform_share_per_teaching_day?: number;
      platform_share_fixed_total?: number;
      platform_total_amount?: number;
    } | null;
    jobOptions?: Partial<Job>;
    grossBudget?: number | null;
    canEdit?: boolean;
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
    can_edit: canEdit,
    can_duplicate: true,
    claims: [],
    gross_budget: grossBudget,
  });
  return render(
    <QueryClientProvider client={client}>
      <JobPricingPanel job={{ ...job, ...jobOptions }} />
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

beforeEach(() => {
  rpc.mockResolvedValue({ data: null, error: null });
});

afterEach(() => {
  cleanup();
  rpc.mockReset();
  vi.mocked(trainingOfferCompensation).mockReset();
});

it("reads only the authoritative commission snapshot for a filled single-position job", async () => {
  await i18n.changeLanguage("en");
  const actor = "fictional-finance-actor";
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  client.setQueryData(commissionAccessQuery(actor).queryKey, {
    can_manage_gross: true,
    can_manage_client_memberships: false,
    can_request: false,
  });
  const request = {
    order: () => request,
    abortSignal: async () => ({ data: [fee()], error: null }),
  };
  rpc.mockReturnValue(request);
  render(
    <QueryClientProvider client={client}>
      <JobPricingPanel job={job} />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("€448.83")).toBeVisible();
  expect(rpc).toHaveBeenCalledExactlyOnceWith("job_commission_report", {
    p_job_id: job.id,
  });
});

it("shows a failed filled-job report and retries without waiting on a disabled policy", async () => {
  await i18n.changeLanguage("en");
  const actor = "fictional-finance-actor";
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  client.setQueryData(commissionAccessQuery(actor).queryKey, {
    can_manage_gross: true,
    can_manage_client_memberships: false,
    can_request: false,
  });
  const abortSignal = vi
    .fn()
    .mockResolvedValueOnce({ data: null, error: { code: "42501" } })
    .mockResolvedValueOnce({ data: [fee()], error: null });
  const request = { order: () => request, abortSignal };
  rpc.mockReturnValue(request);
  render(
    <QueryClientProvider client={client}>
      <JobPricingPanel job={job} />
    </QueryClientProvider>,
  );
  const alert = await screen.findByRole("alert");
  await userEvent.click(within(alert).getByRole("button"));
  expect(await screen.findByText("€448.83")).toBeVisible();
  expect(rpc.mock.calls.map(([name]) => name)).toEqual([
    "job_commission_report",
    "job_commission_report",
  ]);
});

it("keeps pricing and its allowance disclosure visible when there are no configurable fees", async () => {
  await i18n.changeLanguage("de");
  vi.mocked(trainingOfferCompensation).mockResolvedValue(null);
  const user = userEvent.setup();
  renderPrice([fee()]);

  const pricing = screen.getByText("Auftragspreis & Aufteilung", {
    selector: "h2",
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
  expect(pricing).toBeVisible();
  expect(trainingOfferCompensation).toHaveBeenCalledWith(job.id, "read");
  await user.click(allowances);
  expect(allowances.closest("details")).not.toHaveAttribute("open");
});

it("edits one fixed price per position and sends the same total as the unit amount", async () => {
  await i18n.changeLanguage("de");
  const user = userEvent.setup();
  renderPrice(
    [
      fee({
        claim_id: null,
        gross_amount: 900,
        gross_total_amount: 900,
        currency: "CHF",
      }),
    ],
    {
      canEdit: true,
      jobOptions: { status: "draft", capacity: 2, currency: "CHF" },
    },
  );

  await user.click(
    screen.getByRole("button", { name: "Preisaufteilung bearbeiten" }),
  );
  const dialog = within(screen.getByRole("dialog"));
  const total = dialog.getByRole("spinbutton", {
    name: "Auftragspreis je Position",
  });
  const save = dialog.getByRole("button", {
    name: "Preisaufteilung speichern",
  });
  expect(total).toHaveValue(900);
  expect(total).toHaveAccessibleDescription("CHF");
  expect(dialog.getAllByRole("spinbutton")).toHaveLength(2); // Total and platform share.
  await user.clear(total);
  expect(save).toBeDisabled();
  await user.type(total, "1234.56");
  expect(dialog.getByText(/1\.234,56\s*CHF/)).toBeVisible();
  await user.click(save);

  await waitFor(() => {
    expect(rpc).toHaveBeenCalledWith("set_job_commission", {
      p_job_id: job.id,
      p_gross_amount: 1234.56,
      p_gross_total_amount: 1234.56,
      p_platform_percent: null,
    });
  });
});

it("updates the total using the saved billed quantity for scoped management's day-rate offers", async () => {
  await i18n.changeLanguage("en");
  const user = userEvent.setup();
  renderPrice([], {
    canEdit: true,
    fullFinance: false,
    scopedPricing: true,
    pricePolicy: {
      gross_amount: 100,
      gross_total_amount: 300,
      platform_percent_override: 40,
    },
    jobOptions: { status: "draft", rate_unit: "per_day" },
  });

  await user.click(screen.getByRole("button", { name: "Edit fee split" }));
  const dialog = within(screen.getByRole("dialog"));
  const rate = dialog.getByRole("spinbutton", {
    name: "Full contract fee per unit",
  });
  const share = dialog.getByRole("spinbutton", {
    name: "Platform share for this offer (%)",
  });
  const save = dialog.getByRole("button", { name: "Save fee split" });
  expect(rate).toHaveValue(100);
  expect(
    dialog.queryByRole("spinbutton", { name: "Full total contract fee" }),
  ).not.toBeInTheDocument();
  expect(
    dialog.getByText("Total based on the billed quantity: €300.00"),
  ).toBeVisible();
  await user.clear(rate);
  await user.type(rate, "150.25");
  expect(
    dialog.getByText("Total based on the billed quantity: €450.75"),
  ).toBeVisible();
  await user.clear(share);
  expect(save).toBeDisabled();
  await user.type(share, "37.5");
  await user.click(save);

  await waitFor(() => {
    expect(rpc).toHaveBeenCalledWith("set_job_commission", {
      p_job_id: job.id,
      p_gross_amount: 150.25,
      p_gross_total_amount: 450.75,
      p_platform_percent: 37.5,
    });
  });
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

it("shows only the internal customer price and zero personal fee when billable rows were cached", async () => {
  await i18n.changeLanguage("en");
  rpc.mockResolvedValueOnce({
    data: { amount: 5250, currency: "EUR" },
    error: null,
  });
  renderPrice([fee()], {
    jobOptions: { company_internal: true },
  });
  expect(await screen.findAllByText("€5,250.00")).toHaveLength(2);
  expect(screen.getByText("€0.00")).toBeVisible();
  expect(screen.queryByText("Fictional lecturer A")).not.toBeInTheDocument();
});

it("edits an exact fixed daily split without repricing a saved offer", async () => {
  await i18n.changeLanguage("en");
  const user = userEvent.setup();
  renderPrice([], {
    fullFinance: false,
    scopedPricing: true,
    canEdit: true,
    jobOptions: {
      status: "draft",
      rate_unit: "per_teaching_unit",
      job_sessions: [3, 4, 5].map((day) => ({
        id: `session-${day}`,
        job_id: job.id,
        starts_at: `2030-06-0${day}T08:00:00Z`,
        ends_at: `2030-06-0${day}T09:00:00Z`,
      })),
    },
    pricePolicy: {
      gross_amount: 77.17,
      gross_total_amount: 987.65,
      platform_percent_override: null,
      platform_share_per_teaching_day: 14.03,
      platform_total_amount: 42.09,
    },
  });
  expect(
    screen.getByText("Fixed platform share per teaching day: €14.03"),
  ).toBeVisible();
  expect(screen.getByText("€42.09")).toBeVisible();
  expect(screen.getByText("€945.56")).toBeVisible();
  await user.click(screen.getByRole("button", { name: "Edit fee split" }));
  expect(screen.getByRole("dialog")).toHaveAttribute("data-wide", "true");
  const dialog = within(screen.getByRole("dialog"));
  const basis = dialog.getByLabelText("Platform share basis");
  const save = dialog.getByRole("button", { name: "Save fee split" });
  expect(basis).toHaveValue("daily");
  await user.selectOptions(basis, "percent");
  expect(save).toBeDisabled();
  await user.selectOptions(basis, "daily");
  const amount = dialog.getByLabelText("Platform share per teaching day (EUR)");
  expect(amount).toHaveValue(14.03);
  await user.clear(amount);
  await user.type(amount, "21.01");
  expect(dialog.getByText("€63.03")).toBeVisible();
  expect(dialog.getByText("€924.62")).toBeVisible();
  await user.click(save);
  await waitFor(() =>
    expect(rpc).toHaveBeenCalledWith("set_job_commission_daily", {
      p_job_id: job.id,
      p_gross_amount: 77.17,
      p_gross_total_amount: 987.65,
      p_platform_share_per_teaching_day: 21.01,
    }),
  );
});

it("saves and reopens an exact fixed platform amount for the whole offer", async () => {
  await i18n.changeLanguage("en");
  const user = userEvent.setup();
  renderPrice([], {
    canEdit: true,
    fullFinance: false,
    scopedPricing: true,
    pricePolicy: {
      gross_amount: 900,
      gross_total_amount: 900,
      platform_percent_override: null,
      platform_share_fixed_total: 199.99,
      platform_total_amount: 199.99,
    },
    jobOptions: { status: "draft", rate_unit: "fixed_total" },
  });
  await user.click(screen.getByRole("button", { name: "Edit fee split" }));
  const dialog = within(screen.getByRole("dialog"));
  expect(dialog.getByLabelText("Platform share basis")).toHaveValue("fixed");
  const platform = dialog.getByLabelText("Total platform share");
  expect(platform).toHaveValue(199.99);
  await user.clear(platform);
  await user.type(platform, "300.01");
  await user.click(dialog.getByRole("button", { name: "Save fee split" }));
  await waitFor(() =>
    expect(rpc).toHaveBeenCalledWith("set_job_commission_fixed_total", {
      p_job_id: job.id,
      p_gross_amount: 900,
      p_gross_total_amount: 900,
      p_platform_share_fixed_total: 300.01,
    }),
  );
});

it("recalculates changes from the authorized quote and still submits the original version on save", async () => {
  await i18n.changeLanguage("de");
  const user = userEvent.setup();
  const item = {
    kind: "travel",
    basis: "assignment",
    treatment: "commission",
    customer_rate: "10",
    label: "",
    reason: "",
  } as const;
  const offer = {
    job_id: job.id,
    organisation_id: "fictional-company",
    currency: "EUR",
    editable: true,
    terms_version: 17,
    base_rate: "100",
    rate_unit: "fixed_total",
    sessions: [],
    accepted: [],
    plan: {
      unpaid_breaks: {},
      configuration: { unit_minutes: 45, components: [item] },
    },
    preview: {
      currency: "EUR",
      base_customer: 100,
      base_lecturer: 80,
      customer_total: 110,
      lecturer_total: 88,
      platform_total: 22,
      paid_teaching_minutes: 0,
      teaching_days: 0,
      physical_days: 0,
      components: [
        {
          ...item,
          units: 1,
          customer_amount: 10,
          lecturer_amount: 8,
          platform_amount: 2,
        },
      ],
    },
  } satisfies NonNullable<
    Awaited<ReturnType<typeof trainingOfferCompensation>>
  >;
  vi.mocked(trainingOfferCompensation).mockResolvedValue(offer);
  rpc.mockResolvedValue({ data: [], error: null });
  renderPrice([fee()]);
  await user.click(
    await screen.findByText("Zuschläge und Zusatzhonorare", {
      selector: "summary",
    }),
  );
  await user.click(
    await screen.findByRole("button", {
      name: "Zuschläge und Zusatzhonorare bearbeiten",
    }),
  );
  const rate = screen.getByLabelText("Kundensatz");
  await user.clear(rate);
  await user.type(rate, "25");
  const save = screen.getByRole("button", { name: "Vergütung übernehmen" });
  expect(save).toBeDisabled();
  await user.click(screen.getByRole("button", { name: "Beträge prüfen" }));
  expect(
    await screen.findByText(/Auf Basis des geladenen Angebots/),
  ).toBeVisible();
  expect(trainingOfferCompensation).toHaveBeenCalledTimes(1);
  expect(save).toBeEnabled();
  await user.click(save);
  await waitFor(() =>
    expect(trainingOfferCompensation).toHaveBeenCalledWith(
      job.id,
      "save",
      17,
      expect.objectContaining({
        configuration: {
          unit_minutes: 45,
          components: [expect.objectContaining({ customer_rate: "25" })],
        },
      }),
    ),
  );
});
