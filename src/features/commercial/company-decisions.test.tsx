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
  CompanyDecisionDisclosure,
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

it("updates the exact rejection list after confirmation and makes a rejected lecturer eligible again on request", async () => {
  await i18n.changeLanguage("de");
  const person = { claim_id: "claim-a", lecturer_name: "Alex Example" };
  let declined = false;
  let restored = false;
  fake.rpc.mockImplementation((name: string) => {
    switch (name) {
      case "company_lecturer_decisions":
        return response(
          declined
            ? []
            : [
                {
                  ...person,
                  status: "pending",
                  deadline: "2030-01-01T12:00:00Z",
                  can_reject: true,
                },
              ],
        );
      case "company_rejected_lecturers":
        return response(declined && !restored ? [person] : []);
      case "decide_company_lecturer":
        declined = true;
        return response(null);
      case "release_company_rejection":
        restored = true;
        return response(null);
      default:
        return response([]);
    }
  });
  const client = new QueryClient({
    defaultOptions: {
      queries: { retry: false, staleTime: Infinity },
      mutations: { retry: false },
    },
  });
  const user = userEvent.setup();
  render(
    <QueryClientProvider client={client}>
      <CompanyDecisionDisclosure
        actor="company"
        job="job"
        zone="Europe/Berlin"
      />
    </QueryClientProvider>,
  );
  await user.click(screen.getByText("Besetzung prüfen"));
  expect(await screen.findByText("Alex Example")).toBeInTheDocument();
  expect(
    screen.getByText(/Ohne Entscheidung automatisch bestätigt/),
  ).toBeInTheDocument();
  await waitFor(() =>
    expect(
      client.getQueryState(["company-rejected-lecturers", "company", "job"])
        ?.status,
    ).toBe("success"),
  );
  expect(
    screen.queryByRole("heading", { name: "Abgelehnte Dozierende" }),
  ).not.toBeInTheDocument();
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
  expect(
    await screen.findByRole("heading", { name: "Abgelehnte Dozierende" }),
  ).toBeVisible();
  const lift = screen.getByRole("button", { name: "Ablehnung aufheben" });
  await user.click(lift);
  expect(fake.rpc).not.toHaveBeenCalledWith(
    "release_company_rejection",
    expect.anything(),
  );
  await user.click(
    within(screen.getByRole("dialog")).getByRole("button", {
      name: "Ablehnung verbindlich aufheben",
    }),
  );
  await waitFor(() => expect(lift).not.toBeInTheDocument());
  expect(fake.rpc).toHaveBeenCalledWith("release_company_rejection", {
    p_claim: person.claim_id,
  });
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
      <CompanyDecisionDisclosure
        actor="company"
        job="job"
        zone="Europe/Berlin"
      />
    </QueryClientProvider>,
  );
  await userEvent.click(screen.getByText("Besetzung prüfen"));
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
