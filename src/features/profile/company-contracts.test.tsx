import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  cleanup,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";
import { ProfileCompanyContracts } from "./company-contracts";

const { from, rpc, companyFilter, upload } = vi.hoisted(() => ({
  from: vi.fn(),
  rpc: vi.fn(),
  companyFilter: vi.fn(),
  upload: vi.fn(),
}));
vi.mock("../../lib/supabase", () => ({ db: () => ({ from, rpc }) }));
vi.mock("../files/api", () => ({
  uploadOrganisationContract: upload,
  saveOrganisationContract: vi.fn(),
}));
afterEach(() => {
  cleanup();
  vi.resetAllMocks();
});

const ownCompany = "9fc0be73-43d7-427d-8bc7-6426be1678d4";
const otherCompany = "1475b60f-833c-4cf3-a266-63abdba8aed9";

function showProfileContracts(memberships: string[]) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <ProfileCompanyContracts actor="own-actor" />
    </QueryClientProvider>,
  );
  expect(from).not.toHaveBeenCalled();
  return memberships;
}

it("requests only active own company IDs before opening and saving PDFs in the selected dossier", async () => {
  const memberships = [ownCompany];
  rpc.mockImplementation((name, args) => {
    if (name === "organisation_directory") {
      expect(args).toEqual({ p_lookup: "memberships", user: "own-actor" });
      return Promise.resolve({
        data: memberships.map((organisation_id) => ({ organisation_id })),
        error: null,
      });
    }
    return name === "client_organisations"
      ? {
          in: (column: string, ids: string[]) => ({
            abortSignal: async () => {
              companyFilter(column, ids);
              const directory = [
                { id: ownCompany, name: "Fictional own company" },
                { id: otherCompany, name: "Different company" },
              ];
              return {
                error: null,
                data: directory.filter(({ id }) => ids.includes(id)),
              };
            },
          }),
        }
      : {
          abortSignal: async () => ({
            data: { items: [], has_more: false },
            error: null,
          }),
        };
  });
  upload.mockResolvedValue(undefined);
  showProfileContracts(memberships);
  const region = await screen.findByRole("region", {
    name: "Unternehmensverträge",
  });
  expect(within(region).getAllByRole("button")).toHaveLength(1);
  expect(companyFilter).toHaveBeenCalledExactlyOnceWith("id", [ownCompany]);
  expect(
    within(region).queryByText("Different company"),
  ).not.toBeInTheDocument();
  expect(rpc).not.toHaveBeenCalledWith(
    "organisation_contracts",
    expect.anything(),
  );
  const user = userEvent.setup();
  await user.click(
    within(region).getByRole("button", { name: /Fictional own company/ }),
  );
  const dialog = screen.getByRole("dialog", { name: "Unternehmensverträge" });
  expect(dialog).toHaveAccessibleDescription("Fictional own company");
  const pdf = new File(["synthetic"], "Company agreement.pdf", {
    type: "application/pdf",
  });
  await user.upload(
    await within(dialog).findByLabelText("Vertrag als PDF auswählen"),
    pdf,
  );
  await user.click(
    within(dialog).getByRole("button", { name: "PDF hochladen" }),
  );
  expect(await within(dialog).findByText("Vertrag hinterlegt.")).toBeVisible();
  expect(upload).toHaveBeenCalledExactlyOnceWith(
    pdf,
    ownCompany,
    expect.any(String),
  );
  expect(rpc).toHaveBeenCalledWith("organisation_contracts", {
    p_organisation_id: ownCompany,
  });
  expect(rpc).not.toHaveBeenCalledWith("organisation_contracts", {
    p_organisation_id: otherCompany,
  });
});

it("does not load the company directory or offer an upload without an active membership", async () => {
  rpc.mockImplementation((name, args) => {
    expect(name).toBe("organisation_directory");
    expect(args).toEqual({ p_lookup: "memberships", user: "own-actor" });
    return Promise.resolve({ data: [], error: null });
  });
  showProfileContracts([]);
  await waitFor(() =>
    expect(screen.queryByRole("status")).not.toBeInTheDocument(),
  );
  expect(rpc).toHaveBeenCalledExactlyOnceWith("organisation_directory", {
    p_lookup: "memberships",
    user: "own-actor",
  });
  expect(screen.queryByRole("button")).not.toBeInTheDocument();
});
