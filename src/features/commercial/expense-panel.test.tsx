import { afterEach, expect, it, vi } from "vitest";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import i18n from "../../lib/i18n";
import ExpensesPanel from "./expense-panel";

const { rpc, getSession, downloadCsv } = vi.hoisted(() => ({
  rpc: vi.fn(),
  getSession: vi.fn(),
  downloadCsv: vi.fn(),
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({ rpc, auth: { getSession } }),
}));
vi.mock("../../lib/csv", () => ({ downloadCsv }));

let client: QueryClient;
afterEach(() => {
  cleanup();
  client?.clear();
  rpc.mockReset();
  getSession.mockReset();
  downloadCsv.mockReset();
});

it("keeps the current report when the entered range exceeds the server limit", async () => {
  await i18n.changeLanguage("de");
  rpc.mockReturnValue({
    abortSignal: async () => ({ data: { items: [], totals: [] }, error: null }),
  });
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <ExpensesPanel
        actor="fictional-lecturer"
        boundary={null}
        zone="Australia/Brisbane"
        manager={false}
      />
    </QueryClientProvider>,
  );
  const user = userEvent.setup();
  await user.click(
    screen.getByText("Auslagen und Erstattungen", { selector: "summary" }),
  );
  const from = await screen.findByLabelText("Von");
  const through = screen.getByLabelText("Bis einschließlich");
  const apply = screen.getByRole("button", { name: "Zeitraum anwenden" });
  await screen.findByText("Für diesen Zeitraum sind keine Auslagen vorhanden.");
  fireEvent.change(from, { target: { value: "2024-01-01" } });
  fireEvent.change(through, { target: { value: "2025-01-01" } });
  await user.click(apply);
  expect(screen.getByRole("alert")).toHaveTextContent(
    "höchstens 366 Kalendertagen",
  );
  expect(rpc).toHaveBeenCalledTimes(1);
  expect(
    screen.getByText("Für diesen Zeitraum sind keine Auslagen vorhanden."),
  ).toBeVisible();

  fireEvent.change(through, { target: { value: "2024-12-31" } });
  await user.click(apply);
  await waitFor(() => expect(rpc).toHaveBeenCalledTimes(2));
  expect(rpc).toHaveBeenLastCalledWith(
    "lecturer_expense_report",
    expect.objectContaining({ p_from: "2024-01-01", p_through: "2024-12-31" }),
    { get: true },
  );
});

it("queries only the applied personal expense filter after changing the period", async () => {
  await i18n.changeLanguage("de");
  rpc.mockReturnValue({
    abortSignal: async () => ({ data: { items: [], totals: [] }, error: null }),
  });
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <ExpensesPanel
        actor="fictional-lecturer"
        boundary={null}
        zone="Australia/Brisbane"
        manager={false}
      />
    </QueryClientProvider>,
  );
  const user = userEvent.setup();
  await user.click(
    screen.getByText("Auslagen und Erstattungen", { selector: "summary" }),
  );
  const status = await screen.findByRole("combobox", { name: "Status" });
  await user.selectOptions(status, "submitted");
  await waitFor(() => expect(rpc).toHaveBeenCalledTimes(2));
  fireEvent.change(screen.getByLabelText("Von"), {
    target: { value: "2024-01-01" },
  });
  fireEvent.change(screen.getByLabelText("Bis einschließlich"), {
    target: { value: "2024-12-31" },
  });
  await user.click(screen.getByRole("button", { name: "Zeitraum anwenden" }));
  await waitFor(() => expect(rpc).toHaveBeenCalledTimes(3));
  expect(rpc).toHaveBeenLastCalledWith(
    "lecturer_expense_report",
    expect.objectContaining({
      p_from: "2024-01-01",
      p_through: "2024-12-31",
      p_state: "submitted",
      p_staff: false,
    }),
    { get: true },
  );
  await user.selectOptions(status, "");
  await waitFor(() => expect(rpc).toHaveBeenCalledTimes(4));
  expect(rpc).toHaveBeenLastCalledWith(
    "lecturer_expense_report",
    expect.objectContaining({
      p_from: "2024-01-01",
      p_through: "2024-12-31",
      p_state: undefined,
      p_staff: false,
    }),
    { get: true },
  );
});

it("exports the currently authorised filtered expense rows and stops after permission loss", async () => {
  await i18n.changeLanguage("de");
  const id = "05a37b52-00f2-4c44-9001-000dec001234";
  const actor = "fictional-finance-staff";
  const token = `header.${btoa(JSON.stringify({ session_id: id, aal: "aal2" }))}.fixture`;
  const item = {
    id,
    claim_id: id,
    lecturer_id: id,
    lecturer_name: "Fictional lecturer",
    customer_id: null,
    customer_name: null,
    course_id: null,
    session_id: null,
    session_starts_at: null,
    state: "submitted",
    revision: 1,
    category: "travel",
    spent_on: "2026-04-04",
    description: "Synthetic expense",
    currency: "EUR",
    requested_amount: "23.00",
    approved_amount: null,
    receipt_version_id: id,
    receipt_name: "fixture.pdf",
    review_note: "",
    invoice_id: null,
    invoice_number: null,
    invoice_state: null,
    paid_on: null,
    payment_reference: null,
    title: "Synthetic assignment",
  };
  let allowed = true;
  const setHeader = vi.fn();
  rpc.mockImplementation(() => ({
    setHeader,
    abortSignal: async () =>
      allowed
        ? { data: { items: [{ ...item }], totals: [] }, error: null }
        : { data: null, error: { code: "42501" } },
  }));
  getSession.mockResolvedValue({
    data: { session: { user: { id: actor }, access_token: token } },
    error: null,
  });
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const user = userEvent.setup();
  render(
    <QueryClientProvider client={client}>
      <ExpensesPanel
        actor={actor}
        boundary={`${id}:aal2`}
        zone="Europe/Berlin"
        manager
      />
    </QueryClientProvider>,
  );
  await user.click(
    screen.getByText("Auslagen und Erstattungen", { selector: "summary" }),
  );
  await user.selectOptions(
    await screen.findByRole("combobox", { name: "Status" }),
    "submitted",
  );
  const report = await screen.findByRole("button", {
    name: "Auslagen als CSV exportieren",
  });
  item.requested_amount = "42.00";
  await user.click(report);
  await waitFor(() => expect(downloadCsv).toHaveBeenCalledTimes(1));
  expect(downloadCsv.mock.calls[0][1].flat()).toContain("42.00");
  expect(downloadCsv.mock.calls[0][1].flat()).not.toContain("23.00");
  expect(setHeader).toHaveBeenCalledWith("Authorization", `Bearer ${token}`);
  expect(rpc).toHaveBeenLastCalledWith(
    "lecturer_expense_report",
    expect.objectContaining({ p_staff: true, p_state: "submitted" }),
    { get: true },
  );

  allowed = false;
  await user.click(report);
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Der Auslagenexport konnte nicht abgeschlossen werden.",
  );
  expect(downloadCsv).toHaveBeenCalledTimes(1);
});
