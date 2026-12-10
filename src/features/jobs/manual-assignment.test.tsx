/** Preserve authoritative assignment responses and per-order agreement exceptions in the dialog. */
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import { ManualAssignment } from "./manual-assignment";
import i18n from "../../lib/i18n";

const state = vi.hoisted(() => ({ rpc: vi.fn() }));
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc: state.rpc }) }));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: "admin" } } }),
}));
afterEach(cleanup);
beforeEach(async () => {
  await i18n.changeLanguage("de");
  state.rpc.mockReset();
});

/** Use the native builder shape so candidate queries can consume AbortSignal. */
const candidateRead = (data: unknown) => ({
  abortSignal: () => Promise.resolve({ error: null, data }),
});

it("submits the exact lecturer and reviewed version; keeps dialog pending until online confirmation", async () => {
  let resolve!: (value: unknown) => void;
  const pending = new Promise((r) => (resolve = r));
  state.rpc.mockImplementation((name: string) =>
    name === "manual_assignment_candidates"
      ? candidateRead([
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
          {
            id: "agreement-missing",
            name: "Teacher without agreement",
            eligibility: "prerequisite_missing",
            terms_version: 1000021,
            quote: null,
          },
          {
            id: "outside-audience",
            name: "Teacher outside audience",
            eligibility: "not_eligible",
            terms_version: 1000021,
            quote: null,
          },
          {
            id: "exception",
            name: "Teacher with possible exception",
            eligibility: "exception_available",
            terms_version: 1000021,
            quote: { amount: 200, total_amount: 400, currency: "EUR" },
          },
        ])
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
  const lecturers = await screen.findByLabelText("Dozent:in");
  const assign = screen.getByRole("button", {
    name: "Gesamten Auftrag zuweisen",
  });
  await user.selectOptions(lecturers, "exception");
  expect(assign).toBeDisabled();
  await user.click(
    screen.getByLabelText(
      "Für diesen Auftrag eine Vertragsausnahme bestätigen",
    ),
  );
  expect(assign).toBeEnabled();
  await user.selectOptions(lecturers, "teacher-a");
  expect(screen.getByText("Bevorzugtes Format")).toBeVisible();
  expect(screen.getByText("Bevorzugte Unterrichtstage")).toBeVisible();
  expect(
    screen.getByRole("option", { name: "Busy teacher · Terminüberschneidung" }),
  ).toBeDisabled();
  expect(
    screen.getByRole("option", {
      name: "Teacher without agreement · Passender Vertrag fehlt",
    }),
  ).toBeDisabled();
  expect(
    screen.getByRole("option", {
      name: "Teacher outside audience · Für diesen Auftrag nicht zuweisbar",
    }),
  ).toBeDisabled();
  await user.click(assign);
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

it("shows the replacement refusal immediately while availability is rechecked", async () => {
  let replacementAttempted = false;
  let resolveCandidates!: (value: unknown) => void;
  const pendingAvailability = new Promise(
    (resolve) => (resolveCandidates = resolve),
  );
  const candidate = {
    id: "teacher-a",
    name: "Fictional Teacher",
    eligibility: "eligible",
    terms_version: 42,
    quote: { amount: 200, total_amount: 400, currency: "EUR" },
  };
  state.rpc.mockImplementation((name: string) => {
    if (name === "job_replacement_candidates")
      return replacementAttempted
        ? { abortSignal: () => pendingAvailability }
        : candidateRead([candidate]);
    if (name !== "replace_job_lecturer")
      throw new Error(`Unexpected request ${name}`);
    replacementAttempted = true;
    return { data: { status: "prerequisite_missing" }, error: null };
  });
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const reportKey = [
    "analytics",
    "admin",
    "staff",
    null,
    { from: "2040-01-01", through: "2040-12-31" },
  ];
  client.setQueryData(reportKey, { retained: true });
  const user = userEvent.setup();
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <ManualAssignment
          jobId="job-a"
          version={7}
          published={false}
          replacement={{
            claimId: "previous-claim",
            lecturer: "Previous teacher",
          }}
        />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  await user.click(screen.getByRole("button", { name: "Dozent:in wechseln" }));
  await user.selectOptions(
    await screen.findByLabelText("Dozent:in"),
    "teacher-a",
  );
  await user.type(
    screen.getByLabelText("Grund für den Wechsel"),
    "Fiktiver Grund",
  );
  const submit = screen.getByRole("button", {
    name: "Dozentenwechsel bestätigen",
  });
  await user.click(submit);
  expect(
    await screen.findByText("Passender Vertrag fehlt", { exact: true }),
  ).toBeVisible();
  expect(
    screen.getByRole("dialog", { name: "Previous teacher ersetzen" }),
  ).toBeVisible();
  expect(submit).toBeDisabled();
  expect(client.getQueryState(reportKey)?.isInvalidated).toBe(false);
  expect(state.rpc).toHaveBeenCalledWith("replace_job_lecturer", {
    p_lecturer_id: "teacher-a",
    p_terms_version: 42,
    p_expected_job_version: 7,
    p_request_id: expect.any(String),
    p_claim_id: "previous-claim",
    p_reason: "Fiktiver Grund",
  });
  await act(async () =>
    resolveCandidates({
      data: [{ ...candidate, eligibility: "prerequisite_missing" }],
      error: null,
    }),
  );
  expect(
    await screen.findByRole("option", {
      name: "Fictional Teacher · Passender Vertrag fehlt",
    }),
  ).toBeDisabled();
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
    (name: string, input: { p_terms_version?: number }) => {
      if (name === "manual_assignment_candidates")
        return candidateRead([quote]);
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

const availableLecturer = {
  id: "teacher-a",
  name: "Fictional Teacher",
  eligibility: "eligible",
  terms_version: 42,
  quote: null,
};

/** Use the ordinary manual assignment dialog with a fresh actor cache. */
function renderAssignment() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <ManualAssignment jobId="job-a" version={7} published />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return client;
}

it("waits for a trimmed search, aborts the obsolete request, and clears the old selection", async () => {
  await i18n.changeLanguage("en");
  let abandoned: AbortSignal | undefined;
  state.rpc.mockImplementation((name, input: { p_search: string }) => {
    if (name !== "manual_assignment_candidates") throw new Error(name);
    if (input.p_search === "Busy")
      return {
        abortSignal: (signal: AbortSignal) => {
          abandoned = signal;
          return new Promise(() => {});
        },
      };
    return candidateRead(input.p_search ? [] : [availableLecturer]);
  });
  const client = renderAssignment();
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "Assign lecturer" }));
  await user.selectOptions(
    await screen.findByLabelText("Lecturer", { exact: true }),
    availableLecturer.id,
  );
  const search = screen.getByRole("searchbox", { name: "Find lecturers" });
  const submit = screen.getByRole("button", { name: "Assign complete block" });
  expect(submit).toBeEnabled();
  await user.type(search, " Busy ");
  expect(submit).toBeDisabled();
  await waitFor(() => expect(abandoned).toBeDefined());
  await user.clear(search);
  await user.type(search, " Nobody ");
  expect(abandoned?.aborted).toBe(true);
  expect(await screen.findByText("No matching lecturers found.")).toBeVisible();
  expect(state.rpc.mock.calls.map(([, input]) => input.p_search)).toEqual([
    "",
    "Busy",
    "Nobody",
  ]);
  await user.clear(search);
  expect(await screen.findByLabelText("Lecturer", { exact: true })).toHaveValue(
    "",
  );
  expect(submit).toBeDisabled();
  client.clear();
});

it("retries the frozen request after an uncertain response even after closing the dialog", async () => {
  const writes = vi
    .fn()
    .mockResolvedValueOnce({ data: null, error: new Error("Connection lost") })
    .mockResolvedValueOnce({
      data: { status: "confirmed", claim_id: "claim-a" },
      error: null,
    });
  state.rpc.mockImplementation((name, input) =>
    name === "manual_assignment_candidates"
      ? candidateRead([availableLecturer])
      : writes(name, input),
  );
  const client = renderAssignment();
  const user = userEvent.setup();
  const open = screen.getByRole("button", { name: "Dozent:in zuweisen" });
  await user.click(open);
  await user.selectOptions(
    await screen.findByLabelText("Dozent:in"),
    availableLecturer.id,
  );
  await user.click(
    screen.getByRole("button", { name: "Gesamten Auftrag zuweisen" }),
  );
  const retryName = "Dieselbe Zuweisung erneut prüfen";
  await screen.findByRole("button", { name: retryName });
  expect(screen.getByLabelText("Dozent:innen suchen")).toBeDisabled();
  await user.click(screen.getByRole("button", { name: "Schließen" }));
  const reviewAgain = screen.getByRole("button", {
    name: "Dozent:in zuweisen",
  });
  await waitFor(() => expect(reviewAgain).toHaveFocus());
  await user.click(reviewAgain);
  await user.click(await screen.findByRole("button", { name: retryName }));
  await waitFor(() =>
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
  );
  expect(writes).toHaveBeenCalledTimes(2);
  expect(writes.mock.calls[0]).toEqual(writes.mock.calls[1]);
  client.clear();
});
