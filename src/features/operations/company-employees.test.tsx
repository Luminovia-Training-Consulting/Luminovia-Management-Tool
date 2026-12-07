/** Staff can manage distinct accounts without deleting a portal login or crossing company context. */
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
import { CompanyEmployees } from "./company-employees";

const calls = vi.hoisted(() => ({ read: vi.fn(), account: vi.fn() }));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    rpc: (...args: unknown[]) => ({ abortSignal: () => calls.read(...args) }),
  }),
}));
vi.mock("../accounts/api", () => ({ accountRequest: calls.account }));

const company = "42aa893c-4a43-4efb-8710-912c6866e785";
const nextCompany = "16dd819d-35c3-4629-8570-0b106558470f";
const current = {
  id: "ba468120-e4cd-4cd7-8caf-064a6fca0d36",
  display_name: "Fictional employee one",
  email: "employee-one@example.invalid",
  active: true,
  added_at: "2026-03-20T08:00:00Z",
  can_manage: true,
};
const retained = {
  id: "c7251797-a045-4afd-8058-32657efc209a",
  display_name: "Fictional employee two",
  email: "employee-two@example.invalid",
  active: false,
  added_at: "2026-02-20T08:00:00Z",
  can_manage: false,
};

function mount(
  archived = false,
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } }),
) {
  const view = (companyId: string) => (
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <CompanyEmployees
          key={companyId}
          actor="staff-fixture"
          company={companyId}
          companyName="Fictional company"
          archived={archived}
        />
      </MemoryRouter>
    </QueryClientProvider>
  );
  const result = render(view(company));
  return { switchCompany: () => result.rerender(view(nextCompany)) };
}
afterEach(() => {
  cleanup();
  calls.read.mockReset();
  calls.account.mockReset();
});

it("lists independently scoped accounts and links to the existing creation and settings forms", async () => {
  await i18n.changeLanguage("en");
  calls.read.mockResolvedValue({
    data: { items: [current, retained], has_more: false },
    error: null,
  });
  mount();
  expect(await screen.findByText(current.email)).toBeVisible();
  expect(screen.getByText("Account disabled")).toBeVisible();
  expect(
    screen.getByRole("link", { name: "Create employee account" }),
  ).toHaveAttribute("href", `/admin/accounts?company=${company}`);
  expect(
    screen.getByRole("link", {
      name: `Account settings for ${current.display_name}`,
    }),
  ).toHaveAttribute("href", `/admin/accounts?user=${current.id}`);
  expect(
    screen.queryByRole("link", {
      name: `Account settings for ${retained.display_name}`,
    }),
  ).not.toBeInTheDocument();
  expect(calls.read).toHaveBeenCalledWith("company_employee_accounts", {
    p_organisation_id: company,
  });
});

it("removes only the selected account's company binding after confirmation", async () => {
  await i18n.changeLanguage("en");
  calls.read.mockResolvedValue({
    data: { items: [current, retained], has_more: false },
    error: null,
  });
  calls.account.mockImplementation(async () => {
    calls.read.mockResolvedValue({
      data: { items: [retained], has_more: false },
      error: null,
    });
  });
  const user = userEvent.setup();
  mount();
  await user.click(
    await screen.findByRole("button", {
      name: `Remove company access for ${current.display_name}`,
    }),
  );
  const dialog = within(
    screen.getByRole("dialog", { name: "Remove company access" }),
  );
  expect(
    dialog.getByText(/will lose access to Fictional company/),
  ).toBeVisible();
  expect(calls.account).not.toHaveBeenCalled();
  await user.click(
    dialog.getByRole("button", { name: "Remove company access" }),
  );
  expect(
    await screen.findByText("The company access was removed."),
  ).toBeVisible();
  expect(calls.account).toHaveBeenCalledExactlyOnceWith(
    `users/${current.id}/organisations/${company}`,
    "DELETE",
  );
  expect(screen.queryByText(current.display_name)).not.toBeInTheDocument();
  expect(screen.getByText(retained.display_name)).toBeVisible();
  await waitFor(() =>
    expect(
      screen.getByRole("heading", { name: "Employee accounts" }),
    ).toHaveFocus(),
  );
});

it("pages using the last membership cursor and clears the previous organisation's data", async () => {
  await i18n.changeLanguage("en");
  calls.read.mockImplementation(async (_name, input) => ({
    data:
      input.p_organisation_id === nextCompany
        ? { items: [], has_more: false }
        : input.p_before_id
          ? { items: [retained], has_more: false }
          : { items: [current], has_more: true },
    error: null,
  }));
  const user = userEvent.setup();
  const { switchCompany } = mount(true);
  await user.click(
    await screen.findByRole("button", { name: "More employees" }),
  );
  expect(await screen.findByText(retained.display_name)).toBeVisible();
  expect(calls.read).toHaveBeenCalledWith("company_employee_accounts", {
    p_organisation_id: company,
    p_before_at: current.added_at,
    p_before_id: current.id,
  });
  expect(
    screen.queryByRole("link", { name: "Create employee account" }),
  ).not.toBeInTheDocument();
  switchCompany();
  expect(
    await screen.findByText(/No employee accounts are linked/),
  ).toBeVisible();
  expect(screen.queryByText(current.display_name)).not.toBeInTheDocument();
  expect(screen.queryByText(retained.display_name)).not.toBeInTheDocument();
});
