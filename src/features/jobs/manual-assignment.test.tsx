import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import { ManualAssignment } from "./manual-assignment";
import "../../lib/i18n";

const state = vi.hoisted(() => ({ rpc: vi.fn() }));
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc: state.rpc }) }));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: "admin" } } }),
}));
afterEach(cleanup);
beforeEach(() => {
  state.rpc.mockReset();
});
it("submits the exact lecturer and reviewed version; keeps dialog pending until online confirmation", async () => {
  let resolve!: (value: unknown) => void;
  const pending = new Promise((r) => (resolve = r));
  state.rpc.mockImplementation(async (name: string) =>
    name === "manual_assignment_candidates"
      ? {
          error: null,
          data: [
            {
              id: "teacher-a",
              name: "Fictional Teacher",
              eligibility: "eligible",
              terms_version: 1000021,
              match_reasons: ["format", "weekdays"],
              quote: { amount: 200, total_amount: 400, currency: "EUR" },
            },
            {
              id: "busy",
              name: "Busy teacher",
              eligibility: "conflict",
              terms_version: 1000021,
              quote: null,
            },
          ],
        }
      : pending,
  );
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const user = userEvent.setup();
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <ManualAssignment jobId="job-a" version={7} published />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  await user.click(screen.getByRole("button", { name: "Dozent:in zuweisen" }));
  await user.selectOptions(
    await screen.findByLabelText("Dozent:in"),
    "teacher-a",
  );
  expect(screen.getByText("Bevorzugtes Format")).toBeVisible();
  expect(screen.getByText("Bevorzugte Unterrichtstage")).toBeVisible();
  expect(
    screen.getByRole("option", { name: "Busy teacher · Terminüberschneidung" }),
  ).toBeDisabled();
  await user.click(
    screen.getByRole("button", { name: "Gesamten Auftrag zuweisen" }),
  );
  // The operator retains the exact reviewed candidate until the receipt arrives.
  expect(screen.getByRole("button", { name: "Schließen" })).toBeDisabled();
  expect(screen.getByLabelText("Dozent:innen suchen")).toBeDisabled();
  expect(screen.getByLabelText("Dozent:in")).toBeDisabled();
  await user.keyboard("{Escape}");
  expect(screen.getByRole("dialog")).toBeVisible();
  expect(screen.getByLabelText("Dozent:in")).toHaveValue("teacher-a");
  expect(state.rpc).toHaveBeenCalledWith("manual_assign_job", {
    p_job_id: "job-a",
    p_lecturer_id: "teacher-a",
    p_terms_version: 1000021,
    p_expected_job_version: 7,
    p_request_id: expect.any(String),
  });
  await act(async () =>
    resolve({
      error: null,
      data: { status: "confirmed", claim_id: "claim-a" },
    }),
  );
  await waitFor(() =>
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
  );
  client.clear();
});

it("requires review of a revised fee after the server rejects an outdated quote", async () => {
  let quote = {
    id: "teacher-a",
    name: "Fictional Teacher",
    eligibility: "eligible",
    terms_version: 1000021,
    quote: { amount: 200, total_amount: 400, currency: "EUR" },
  };
  state.rpc.mockImplementation(
    async (name: string, input: { p_terms_version?: number }) => {
      if (name === "manual_assignment_candidates")
        return { data: [quote], error: null };
      if (name !== "manual_assign_job")
        throw new Error(`Unexpected request ${name}`);
      if (input.p_terms_version === 1000021) {
        quote = {
          ...quote,
          terms_version: 1000022,
          quote: { amount: 250, total_amount: 500, currency: "EUR" },
        };
        return { data: { status: "terms_changed" }, error: null };
      }
      return {
        data: { status: "confirmed", claim_id: "claim-a" },
        error: null,
      };
    },
  );
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const user = userEvent.setup();
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <ManualAssignment jobId="job-a" version={7} published />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  await user.click(screen.getByRole("button", { name: "Dozent:in zuweisen" }));
  await user.selectOptions(
    await screen.findByLabelText("Dozent:in"),
    "teacher-a",
  );
  const assign = screen.getByRole("button", {
    name: "Gesamten Auftrag zuweisen",
  });
  expect(screen.getByText(/400,00/)).toBeVisible();
  await user.click(assign);

  const review = await screen.findByRole("button", {
    name: "Aktuelle Konditionen geprüft",
  });
  expect(screen.getByText(/500,00/)).toBeVisible();
  expect(assign).toBeDisabled();
  await user.click(assign);
  const writes = () =>
    state.rpc.mock.calls.filter(([name]) => name === "manual_assign_job");
  expect(writes()).toHaveLength(1);
  await user.click(review);
  expect(assign).toBeEnabled();
  await user.click(assign);
  await waitFor(() =>
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
  );

  expect(writes()).toHaveLength(2);
  expect(writes()[1]?.[1]).toMatchObject({
    p_job_id: "job-a",
    p_lecturer_id: "teacher-a",
    p_expected_job_version: 7,
    p_terms_version: 1000022,
  });
  expect(writes()[1]?.[1].p_request_id).not.toBe(writes()[0]?.[1].p_request_id);
  client.clear();
});
