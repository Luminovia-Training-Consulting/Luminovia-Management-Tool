import { afterEach, expect, it, vi } from "vitest";
import {
  cleanup,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import i18n from "../../lib/i18n";
import "./platform-i18n";
import {
  AdditionalCompanyDecisions,
  CompanyDecisions,
} from "./company-decisions";

const fake = vi.hoisted(() => ({ rpc: vi.fn() }));
vi.mock("../../lib/supabase", () => ({ db: () => fake }));

function response(data: unknown) {
  const request = Object.assign(Promise.resolve({ data, error: null }), {
    abortSignal: () => request,
  });
  return request;
}

afterEach(() => {
  cleanup();
  fake.rpc.mockReset();
});

it("shows the deadline and submits rejection only after explicit confirmation", async () => {
  await i18n.changeLanguage("de");
  fake.rpc.mockImplementation((name: string) =>
    name === "company_lecturer_decisions"
      ? response([
          {
            claim_id: "claim-a",
            lecturer_name: "Alex Example",
            status: "pending",
            deadline: "2030-01-01T12:00:00Z",
            can_reject: true,
          },
        ])
      : response([]),
  );
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  const user = userEvent.setup();
  render(
    <QueryClientProvider client={client}>
      <CompanyDecisions actor="company" job="job" zone="Europe/Berlin" />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Alex Example")).toBeInTheDocument();
  expect(
    screen.getByText(/Ohne Entscheidung automatisch bestätigt/),
  ).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Ablehnen" }));
  expect(fake.rpc).not.toHaveBeenCalledWith(
    "decide_company_lecturer",
    expect.anything(),
  );
  const dialog = screen.getByRole("dialog");
  await user.click(within(dialog).getByRole("button", { name: "Ablehnen" }));
  await waitFor(() =>
    expect(fake.rpc).toHaveBeenCalledWith("decide_company_lecturer", {
      p_claim_id: "claim-a",
      p_decision: "rejected",
    }),
  );
  client.clear();
});

it("shows invoiced rejection as pending finance review without promising a release", async () => {
  await i18n.changeLanguage("de");
  fake.rpc.mockImplementation((name: string) =>
    response(
      name === "company_lecturer_decisions"
        ? [
            {
              claim_id: "claim-a",
              lecturer_name: "Alex Example",
              status: "review_required",
              deadline: "2030-01-01T12:00:00Z",
              can_reject: true,
            },
          ]
        : [],
    ),
  );
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <CompanyDecisions actor="company" job="job" zone="Europe/Berlin" />
    </QueryClientProvider>,
  );
  expect(await screen.findByText(/Ablehnung vorgemerkt/)).toHaveTextContent(
    "der Einsatz bleibt bestehen",
  );
  expect(
    screen.queryByRole("button", { name: "Ablehnen" }),
  ).not.toBeInTheDocument();
  client.clear();
});

it("loads only the selected staffing panel on the company's order list", async () => {
  await i18n.changeLanguage("de");
  fake.rpc.mockImplementation((name: string) =>
    response(
      name === "company_jobs_for_deletion"
        ? [
            {
              id: "order-a",
              title: "Fiktiver Kurs A",
              organisation_id: "company",
              organisation_name: "Fiktive Akademie",
            },
            {
              id: "order-b",
              title: "Fiktiver Kurs B",
              organisation_id: "company",
              organisation_name: "Fiktive Akademie",
            },
          ]
        : [],
    ),
  );
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const user = userEvent.setup();
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <AdditionalCompanyDecisions
          actor="company"
          organisationId={null}
          excludedJobs={[]}
          zone="Europe/Berlin"
        />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  await screen.findByRole("heading", { name: "Fiktiver Kurs B" });
  const [first, second] = screen.getAllByRole("article");
  const firstStaffing = within(first).getByText("Besetzung prüfen");
  const secondStaffing = within(second).getByText("Besetzung prüfen");
  expect(fake.rpc.mock.calls).toEqual([["company_jobs_for_deletion"]]);
  await user.click(secondStaffing);
  expect(secondStaffing).toHaveFocus();
  await waitFor(() =>
    expect(fake.rpc.mock.calls).toEqual([
      ["company_jobs_for_deletion"],
      ["company_lecturer_decisions", { p_job_id: "order-b" }],
      ["company_rejected_lecturers", { p_job: "order-b" }],
    ]),
  );
  expect(firstStaffing.closest("details")).not.toHaveAttribute("open");
  expect(secondStaffing.closest("details")).toHaveAttribute("open");
  await user.click(secondStaffing);
  expect(secondStaffing.closest("details")).not.toHaveAttribute("open");
  client.clear();
});
