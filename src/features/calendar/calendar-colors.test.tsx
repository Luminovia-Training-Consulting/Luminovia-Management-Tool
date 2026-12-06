/** Test actor-owned color updates and fixed light palette without loading shared calendar records. */
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import i18n from "../../lib/i18n";
import { CalendarColorPreferences } from "./calendar-colors";
import type { CalendarColors } from "./calendar-color-api";

const fake = vi.hoisted(() => ({
  settings: {} as CalendarColors,
  rpc: vi.fn(),
}));
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc: fake.rpc }) }));
vi.mock("../../lib/online", () => ({
  requireOnline: () => undefined,
  useOnline: () => true,
}));

let client: QueryClient;
afterEach(() => {
  cleanup();
  client?.clear();
  vi.clearAllMocks();
});
beforeEach(async () => {
  await i18n.changeLanguage("de");
  client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  fake.settings = {
    personal_event_color: "#E1EDDA",
    assignment_event_color: "#DCE9F8",
    customer_event_color: "#FFF0C5",
    version: 0,
  };
  fake.rpc.mockImplementation(
    async (
      name: string,
      args?: {
        p_personal_event_color: CalendarColors["personal_event_color"];
        p_assignment_event_color: CalendarColors["assignment_event_color"];
        p_customer_event_color: CalendarColors["customer_event_color"];
      },
    ) => {
      if (name === "get_my_calendar_color_preferences")
        return { data: structuredClone(fake.settings), error: null };
      if (name === "save_my_calendar_color_preferences" && args) {
        fake.settings = {
          personal_event_color: args?.p_personal_event_color,
          assignment_event_color: args?.p_assignment_event_color,
          customer_event_color: args?.p_customer_event_color,
          version: fake.settings.version + 1,
        };
        return { data: structuredClone(fake.settings), error: null };
      }
      return { data: null, error: { code: "unexpected_rpc" } };
    },
  );
});

it("saves only this actor's versioned palette and displays confirmation", async () => {
  render(
    <QueryClientProvider client={client}>
      <CalendarColorPreferences actor="fictional-calendar-owner" />
    </QueryClientProvider>,
  );
  const user = userEvent.setup();
  await user.click(await screen.findByText("Kalenderfarben"));
  await user.selectOptions(
    screen.getByLabelText("Eigene private Termine"),
    "#E6E0F0",
  );
  await user.selectOptions(
    screen.getByLabelText("Von Unternehmen erstellte Kurse und Aufträge"),
    "#F5DDE7",
  );
  await user.click(
    screen.getByRole("button", { name: "Kalenderfarben speichern" }),
  );
  expect(
    await screen.findByText("Deine Kalenderfarben wurden gespeichert."),
  ).toBeVisible();
  expect(fake.rpc).toHaveBeenCalledWith("save_my_calendar_color_preferences", {
    p_expected_version: 0,
    p_personal_event_color: "#E6E0F0",
    p_assignment_event_color: "#DCE9F8",
    p_customer_event_color: "#F5DDE7",
  });
  expect(fake.settings.version).toBe(1);
});

it("keeps the saved choices private to its actor and reloads the same swatches", async () => {
  render(
    <QueryClientProvider client={client}>
      <CalendarColorPreferences actor="fictional-calendar-owner" />
    </QueryClientProvider>,
  );
  const user = userEvent.setup();
  await user.click(await screen.findByText("Kalenderfarben"));
  const selected = screen.getByLabelText("Eigene private Termine");
  expect(selected).toHaveValue("#E1EDDA");
  await user.selectOptions(
    screen.getByLabelText("Kurse und bestätigte Aufträge ohne Unternehmen"),
    "#DFE6EA",
  );
  await user.click(
    screen.getByRole("button", { name: "Kalenderfarben speichern" }),
  );
  await screen.findByText("Deine Kalenderfarben wurden gespeichert.");
  expect(fake.settings.assignment_event_color).toBe("#DFE6EA");
  expect(selected).toHaveValue("#E1EDDA");
  expect(
    screen.getByLabelText("Von Unternehmen erstellte Kurse und Aufträge"),
  ).toHaveValue("#FFF0C5");
});

it("locks every swatch until the submitted palette receives a server response", async () => {
  const initialRpc = fake.rpc.getMockImplementation()!;
  let finish = () => {};
  fake.rpc.mockImplementation((name: string, ...args: unknown[]) => {
    if (name !== "save_my_calendar_color_preferences")
      return initialRpc(name, ...args);
    return new Promise((resolve) => {
      finish = () => resolve(initialRpc(name, ...args));
    });
  });
  render(
    <QueryClientProvider client={client}>
      <CalendarColorPreferences actor="fictional-calendar-owner" />
    </QueryClientProvider>,
  );
  const user = userEvent.setup();
  await user.click(await screen.findByText("Kalenderfarben"));
  const personal = screen.getByLabelText("Eigene private Termine");
  const assignments = screen.getByLabelText(
    "Kurse und bestätigte Aufträge ohne Unternehmen",
  );
  const customer = screen.getByLabelText(
    "Von Unternehmen erstellte Kurse und Aufträge",
  );
  await user.selectOptions(personal, "#E6E0F0");
  await user.click(
    screen.getByRole("button", { name: "Kalenderfarben speichern" }),
  );
  await waitFor(() =>
    expect(fake.rpc).toHaveBeenCalledWith(
      "save_my_calendar_color_preferences",
      expect.objectContaining({ p_personal_event_color: "#E6E0F0" }),
    ),
  );
  expect(personal).toBeDisabled();
  expect(assignments).toBeDisabled();
  expect(customer).toBeDisabled();

  finish();
  expect(
    await screen.findByText("Deine Kalenderfarben wurden gespeichert."),
  ).toBeVisible();
  expect(personal).toBeEnabled();
  expect(assignments).toBeEnabled();
  expect(customer).toBeEnabled();
  expect(personal).toHaveValue("#E6E0F0");
});

it("reloads a conflicting palette and retries only after reviewing the rebased choices", async () => {
  const originalRpc = fake.rpc.getMockImplementation()!;
  fake.rpc.mockImplementation((name: string, ...args: unknown[]) => {
    if (name === "save_my_calendar_color_preferences") {
      const [payload] = args as [{ p_expected_version: number }];
      if (payload.p_expected_version !== fake.settings.version)
        return Promise.resolve({ data: null, error: { code: "PT409" } });
    }
    return originalRpc(name, ...args);
  });
  render(
    <QueryClientProvider client={client}>
      <CalendarColorPreferences actor="fictional-calendar-owner" />
    </QueryClientProvider>,
  );
  const user = userEvent.setup();
  await user.click(await screen.findByText("Kalenderfarben"));
  const personal = screen.getByLabelText("Eigene private Termine");
  const assignments = screen.getByLabelText(
    "Kurse und bestätigte Aufträge ohne Unternehmen",
  );
  const save = screen.getByRole("button", { name: "Kalenderfarben speichern" });
  await user.selectOptions(personal, "#E6E0F0");
  // A different session changes only the assignment swatch after this draft opened.
  fake.settings.assignment_event_color = "#DFE6EA";
  fake.settings.version = 1;

  await user.click(save);
  const reload = await screen.findByRole("button", {
    name: "Aktuelle Farben laden",
  });
  expect(save).toBeDisabled();
  expect(personal).toHaveValue("#E6E0F0");
  await user.click(reload);
  expect(
    await screen.findByText(/Die aktuellen Farben sind geladen/),
  ).toBeVisible();
  expect(personal).toHaveValue("#E6E0F0");
  expect(assignments).toHaveValue("#DFE6EA");
  expect(
    fake.rpc.mock.calls.filter(
      ([name]) => name === "save_my_calendar_color_preferences",
    ),
  ).toHaveLength(1);

  await user.click(save);
  expect(
    await screen.findByText("Deine Kalenderfarben wurden gespeichert."),
  ).toBeVisible();
  expect(fake.rpc).toHaveBeenLastCalledWith(
    "save_my_calendar_color_preferences",
    {
      p_expected_version: 1,
      p_personal_event_color: "#E6E0F0",
      p_assignment_event_color: "#DFE6EA",
      p_customer_event_color: "#FFF0C5",
    },
  );
});
