/** An invitation checks its company against the latest active directory result. */
import { afterEach, expect, it, vi } from "vitest";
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
    queryFn: async () => ({ can_manage_client_memberships: true }),
  }),
}));
vi.mock("../accounts/api", async (original) => ({
  ...(await original<typeof import("../accounts/api")>()),
  accountRequest: fake.request,
  accountRoleCatalogQuery: () => ({
    queryKey: ["account-role-catalog", actor],
    queryFn: async () => [{ role: "client", assignable: true }],
  }),
  accountOrganisationsQuery: () => ({
    queryKey: ["account-organisations", actor],
    queryFn: fake.directory,
  }),
}));
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc: fake.rpc }) }));

let client: QueryClient;
afterEach(() => {
  cleanup();
  client.clear();
  vi.resetAllMocks();
});

it("blocks a previously selected company after a directory error and can still create a company for the retained invitation", async () => {
  await i18n.changeLanguage("en");
  fake.directory.mockResolvedValue([
    { id: existing, name: "Fictional existing company" },
  ]);
  fake.rpc.mockResolvedValue({ data: created, error: null });
  fake.request.mockResolvedValue({ status: "sent" });
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <InviteForm allRoles canAssignRoles canCreateOrganisations />
    </QueryClientProvider>,
  );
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
