/** Prove reviewed billing cases close on the committed receipt without waiting on other modules. */
import { afterEach, expect, it, vi } from "vitest";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import {
  QueryClient,
  QueryClientProvider,
  QueryObserver,
} from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import i18n from "../../lib/i18n";
import "./platform-i18n";
import "./i18n";
import { CompanyFinanceReviews } from "./company-finance-reviews";

const fake = vi.hoisted(() => ({ rpc: vi.fn() }));
vi.mock("../../lib/supabase", () => ({ db: () => fake }));
afterEach(() => {
  cleanup();
  fake.rpc.mockReset();
});
it("keeps an invoiced rejection visible with a next step and no dismiss action", async () => {
  await i18n.changeLanguage("de");
  fake.rpc.mockResolvedValue({
    data: [
      {
        claim_id: "claim",
        job_id: "job",
        job_title: "Example course",
        lecturer_name: "Alex Example",
        requested_at: "2030-01-01T12:00:00Z",
        invoices: [{ number: "FICT-1", status: "submitted" }],
      },
    ],
    error: null,
  });
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <CompanyFinanceReviews actor="manager" zone="Europe/Berlin" />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Example course")).toBeInTheDocument();
  expect(screen.getByText(/FICT-1/)).toHaveTextContent("Eingereicht");
  expect(screen.getByText(/Prüfe die Abrechnung/)).toBeInTheDocument();
  expect(
    screen.getByRole("button", { name: "Prüfung abschließen" }),
  ).toBeDisabled();
  client.clear();
});

it("reports an invalid response instead of crashing the finance page", async () => {
  await i18n.changeLanguage("de");
  fake.rpc.mockResolvedValue({ data: { unexpected: true }, error: null });
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <CompanyFinanceReviews actor="manager" zone="Europe/Berlin" />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  expect(
    await screen.findByText(/Die Entscheidung konnte nicht geladen/),
  ).toBeInTheDocument();
  client.clear();
});

it("documents a reviewed rejection and waits for server confirmation", async () => {
  await i18n.changeLanguage("de");
  let release!: () => void;
  const pendingWrite = new Promise<void>((complete) => (release = complete));
  let resolved = false;
  fake.rpc.mockImplementation(async (name: string) => {
    if (name === "company_invoice_reviews") {
      if (resolved) return new Promise(() => {});
      return {
        data: [
          {
            claim_id: "claim",
            job_id: "job",
            job_title: "Example course",
            lecturer_name: "Alex Example",
            requested_at: "2030-01-01T12:00:00Z",
            invoices: [{ number: "FICT-1", status: "rejected" }],
          },
        ],
        error: null,
      };
    }
    if (name === "resolve_company_invoice_rejection") {
      await pendingWrite;
      resolved = true;
      return { data: null, error: null };
    }
    return { data: null, error: new Error("Unexpected RPC") };
  });
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const profileKey = ["profile", "manager"] as const;
  const decisionKey = ["company-decisions", "manager", "job"] as const;
  const otherDecisionKey = [
    "company-decisions",
    "manager",
    "other-job",
  ] as const;
  for (const key of [profileKey, decisionKey, otherDecisionKey])
    client.setQueryData(key, { retained: true });
  const readProfile = vi.fn(() => new Promise(() => {}));
  const unrelated = new QueryObserver(client, {
    queryKey: profileKey,
    queryFn: readProfile,
    staleTime: Infinity,
  });
  const unsubscribe = unrelated.subscribe(() => {});
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <CompanyFinanceReviews actor="manager" zone="Europe/Berlin" />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Prüfung abschließen" }),
  );
  const confirm = screen.getByRole("button", {
    name: "Prüfung abschließen und Einsatz freigeben",
  });
  expect(confirm).toBeDisabled();
  await user.type(
    screen.getByLabelText(/Dokumentation der Prüfung/),
    "Rechnung wurde geprüft",
  );
  await user.click(confirm);
  await waitFor(() =>
    expect(fake.rpc).toHaveBeenCalledWith("resolve_company_invoice_rejection", {
      p_claim: "claim",
      p_note: "Rechnung wurde geprüft",
    }),
  );
  expect(screen.getByRole("dialog")).toBeVisible();
  await act(async () => release());
  try {
    expect(
      await screen.findByText("Keine vorgemerkten Ablehnungen mit Rechnung."),
    ).toBeVisible();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(readProfile).not.toHaveBeenCalled();
    expect(client.getQueryState(decisionKey)?.isInvalidated).toBe(true);
    expect(client.getQueryState(otherDecisionKey)?.isInvalidated).toBe(false);
    expect(
      fake.rpc.mock.calls.filter(
        ([name]) => name === "company_invoice_reviews",
      ),
    ).toHaveLength(2);
  } finally {
    unsubscribe();
    client.clear();
  }
});
