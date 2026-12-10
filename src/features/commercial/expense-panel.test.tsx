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

const rpc = vi.hoisted(() => vi.fn());
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc }) }));

let client: QueryClient;
afterEach(() => {
  cleanup();
  client?.clear();
  rpc.mockReset();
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
