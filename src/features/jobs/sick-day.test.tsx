import { afterEach, expect, it, vi } from "vitest";
import { cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import i18n from "../../lib/i18n";
import type { Claim } from "../../lib/types";
import { JobSickDay } from "./sick-day";

const rpc = vi.hoisted(() => vi.fn());
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc }) }));

const claim: Claim = {
  id: "fictional-claim",
  job_id: "fictional-job",
  lecturer_id: "fictional-lecturer",
  status: "confirmed",
  amount: 100,
  currency: "AUD",
  rate_unit: "fixed_total",
  total_amount: 100,
  terms: "",
  terms_version: 1,
  created_at: "2026-11-30T00:00:00Z",
  assignment_sessions: [1, 2].map((day) => ({
    id: `session-${day}`,
    claim_id: "fictional-claim",
    starts_at: `2026-12-0${day}T01:00:00Z`,
    ends_at: `2026-12-0${day}T02:00:00Z`,
  })),
};
const title = "Für einen Unterrichtstag krankmelden";
const confirm = "Krankmeldung bestätigen";
const clients: QueryClient[] = [];

afterEach(() => {
  cleanup();
  clients.splice(0).forEach((client) => client.clear());
  vi.restoreAllMocks();
  rpc.mockReset();
});

async function setup() {
  await i18n.changeLanguage("de");
  const clock = vi
    .spyOn(Date, "now")
    .mockReturnValue(Date.parse("2026-11-30T10:00:00Z"));
  const client = new QueryClient();
  clients.push(client);
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <JobSickDay claim={claim} zone="Australia/Brisbane" />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return clock;
}

it("selects the next valid teaching day when the first starts before opening the dialog", async () => {
  const user = userEvent.setup();
  const clock = await setup();
  clock.mockReturnValue(Date.parse("2026-12-01T01:00:00Z"));
  await user.click(screen.getByRole("button", { name: title }));
  const dialog = within(screen.getByRole("dialog"));
  expect(dialog.getByRole("combobox", { name: "Unterrichtstag" })).toHaveValue(
    "2026-12-02",
  );
  expect(dialog.getByRole("button", { name: confirm })).toBeEnabled();
});

it("never sends a release for a date that expires while the dialog is open", async () => {
  const user = userEvent.setup();
  const clock = await setup();
  await user.click(screen.getByRole("button", { name: title }));
  const dialog = within(screen.getByRole("dialog"));
  clock.mockReturnValue(Date.parse("2026-12-02T01:00:00Z"));
  await user.click(dialog.getByRole("button", { name: confirm }));
  expect(dialog.getByText(/keine bevorstehenden Termine mehr/)).toBeVisible();
  expect(dialog.getByRole("button", { name: confirm })).toBeDisabled();
  expect(rpc).not.toHaveBeenCalled();
});
