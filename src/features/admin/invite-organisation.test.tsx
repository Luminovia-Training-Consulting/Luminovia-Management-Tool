/** An invitation checks its company against the latest active directory result. */
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import i18n from "../../lib/i18n";
import { InviteForm } from "./invite";

const fake = vi.hoisted(() => ({
  access: vi.fn(),
  catalog: vi.fn(),
  directory: vi.fn(),
  request: vi.fn(),
  rpc: vi.fn(),
}));
const actor = "fictional-admin";
const existing = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const created = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";

vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: actor } } }),
}));
vi.mock("../commercial/commission-api", () => ({
  commissionAccessQuery: () => ({
    queryKey: ["commission-access", actor],
    queryFn: fake.access,
  }),
}));
vi.mock("../accounts/api", async (original) => ({
  ...(await original<typeof import("../accounts/api")>()),
  accountRequest: fake.request,
  accountRoleCatalogQuery: () => ({
    queryKey: ["account-role-catalog", actor],
    queryFn: fake.catalog,
  }),
  accountOrganisationsQuery: () => ({
    queryKey: ["account-organisations", actor],
    queryFn: fake.directory,
  }),
}));
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc: fake.rpc }) }));

let client: QueryClient;
beforeEach(() => {
  fake.catalog.mockResolvedValue([
    { role: "client", assignable: true },
    { role: "lecturer", assignable: true },
    { role: "guest", assignable: true },
    { role: "management", assignable: false },
    { role: "admin", assignable: false },
    { role: "owner", assignable: false },
  ]);
  fake.access.mockResolvedValue({ can_manage_client_memberships: true });
  fake.request.mockResolvedValue({ status: "sent" });
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
});
afterEach(() => {
  cleanup();
  client.clear();
  vi.resetAllMocks();
});

function mount() {
  render(
    <QueryClientProvider client={client}>
      <InviteForm allRoles canAssignRoles canCreateOrganisations />
    </QueryClientProvider>,
  );
}

it("blocks a previously selected company after a directory error and can still create a company for the retained invitation", async () => {
  await i18n.changeLanguage("en");
  fake.directory.mockResolvedValue([
    { id: existing, name: "Fictional existing company" },
  ]);
  fake.rpc.mockResolvedValue({ data: created, error: null });
  mount();
  const user = userEvent.setup();
  await user.type(screen.getByLabelText("Email"), "contact@example.invalid");
  await user.type(screen.getByLabelText("Display name"), "Fictional contact");
  await screen.findByRole("option", { name: /^Company$/ });
  await user.selectOptions(screen.getByLabelText("Account role"), "client");
  await screen.findByRole("option", { name: "Fictional existing company" });
  const picker = screen.getByLabelText("Linked company");
  await user.selectOptions(picker, existing);
  const submit = screen.getByRole("button", { name: "Send invitation" });
  expect(submit).toBeEnabled();

  let rejectDirectory!: (error: Error) => void;
  const pendingDirectory = new Promise((_, reject) => {
    rejectDirectory = reject;
  });
  fake.directory.mockReturnValue(pendingDirectory);
  const refresh = client.invalidateQueries({
    queryKey: ["account-organisations", actor],
  });
  await waitFor(() => expect(submit).toBeDisabled());
  expect(picker).toHaveValue(existing);

  await act(async () => {
    rejectDirectory(new Error("directory unavailable"));
    await refresh;
  });
  fake.directory.mockRejectedValue(new Error("directory unavailable"));
  await waitFor(() => expect(picker).toHaveValue(""));
  expect(submit).toBeDisabled();
  await act(async () => {
    fireEvent.submit(submit.closest("form")!);
  });
  expect(fake.request).not.toHaveBeenCalled();

  await user.selectOptions(picker, "new-organisation");
  const companyName = screen.getByLabelText("Organisation name");
  await user.clear(companyName);
  await user.type(companyName, "Fictional new company");
  await user.click(submit);
  await waitFor(() => expect(fake.request).toHaveBeenCalledOnce());
  expect(fake.rpc).toHaveBeenCalledWith("create_account_organisation", {
    p_name: "Fictional new company",
    p_request_id: expect.any(String),
  });
  expect(fake.request).toHaveBeenCalledWith(
    "invitations",
    "POST",
    expect.objectContaining({
      email: "contact@example.invalid",
      display_name: "Fictional contact",
      organisation_id: created,
    }),
  );
});

it.each([
  ["lecturer", "pending"],
  ["guest", "failed"],
] as const)(
  "lets management invite a catalog-approved %s while company access is %s",
  async (role, status) => {
    await i18n.changeLanguage("en");
    if (status === "pending")
      fake.access.mockImplementation(() => new Promise(() => {}));
    else fake.access.mockRejectedValue(new Error("company access unavailable"));
    mount();
    const user = userEvent.setup();
    await user.type(screen.getByLabelText("Email"), "person@example.invalid");
    await user.type(
      screen.getByLabelText("Display name"),
      "Fictional instructor",
    );
    const picker = screen.getByLabelText("Account role");
    await screen.findByRole("option", { name: /^Company$/ });
    expect(
      screen.queryByRole("option", { name: "Platform management" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("option", { name: "Administration" }),
    ).not.toBeInTheDocument();
    await user.selectOptions(picker, "client");
    await waitFor(() => expect(fake.access).toHaveBeenCalled());
    if (status === "pending") expect(screen.getByRole("status")).toBeVisible();
    else
      expect(
        await screen.findByRole("button", { name: "Try again" }),
      ).toBeVisible();
    expect(
      screen.getByRole("button", { name: "Send invitation" }),
    ).toBeDisabled();
    expect(screen.queryByLabelText("Linked company")).not.toBeInTheDocument();
    await user.selectOptions(picker, role);
    await user.click(screen.getByRole("button", { name: "Send invitation" }));
    await waitFor(() =>
      expect(fake.request).toHaveBeenCalledWith(
        "invitations",
        "POST",
        expect.objectContaining({ role, organisation_id: null }),
      ),
    );
    expect(fake.directory).not.toHaveBeenCalled();
  },
);

it("retries a failed company permission check before exposing the company picker and preserves the invitation details", async () => {
  await i18n.changeLanguage("en");
  fake.access.mockRejectedValueOnce(new Error("company access unavailable"));
  fake.directory.mockResolvedValue([
    { id: existing, name: "Fictional company" },
  ]);
  mount();
  const user = userEvent.setup();
  await user.type(screen.getByLabelText("Email"), "staff@example.invalid");
  await user.type(screen.getByLabelText("Display name"), "Fictional contact");
  await screen.findByRole("option", { name: /^Company$/ });
  await user.selectOptions(screen.getByLabelText("Account role"), "client");
  const retry = await screen.findByRole("button", { name: "Try again" });
  expect(
    screen.getByRole("button", { name: "Send invitation" }),
  ).toBeDisabled();
  expect(screen.queryByLabelText("Linked company")).not.toBeInTheDocument();
  expect(fake.request).not.toHaveBeenCalled();
  expect(retry).toHaveAttribute("type", "button");
  await user.click(retry);
  const company = await screen.findByLabelText("Linked company");
  await screen.findByRole("option", { name: "Fictional company" });
  expect(screen.getByLabelText("Email")).toHaveValue("staff@example.invalid");
  await user.selectOptions(company, existing);
  await user.click(screen.getByRole("button", { name: "Send invitation" }));
  await waitFor(() =>
    expect(fake.request).toHaveBeenCalledWith(
      "invitations",
      "POST",
      expect.objectContaining({
        role: "client",
        email: "staff@example.invalid",
        display_name: "Fictional contact",
        organisation_id: existing,
      }),
    ),
  );
});

it("offers an in-form recovery when the account role catalog fails", async () => {
  await i18n.changeLanguage("en");
  fake.catalog.mockRejectedValueOnce(new Error("catalog unavailable"));
  mount();
  const user = userEvent.setup();
  await user.type(screen.getByLabelText("Email"), "guest@example.invalid");
  const retry = await screen.findByRole("button", { name: "Try again" });
  expect(screen.getByLabelText("Account role")).toBeDisabled();
  await user.click(retry);
  await screen.findByRole("option", { name: "Guest" });
  expect(screen.getByLabelText("Email")).toHaveValue("guest@example.invalid");
  await user.selectOptions(screen.getByLabelText("Account role"), "guest");
  await user.click(screen.getByRole("button", { name: "Send invitation" }));
  await waitFor(() =>
    expect(fake.request).toHaveBeenCalledWith(
      "invitations",
      "POST",
      expect.objectContaining({ role: "guest", organisation_id: null }),
    ),
  );
});
