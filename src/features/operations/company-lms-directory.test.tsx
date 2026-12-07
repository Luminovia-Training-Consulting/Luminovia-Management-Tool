import { afterEach, expect, it, vi } from "vitest";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import i18n from "../../lib/i18n";
import { CompanyLmsDirectory } from "./company-lms-directory";

const fake = vi.hoisted(() => ({
  rpc: vi.fn(),
  from: vi.fn(),
  invite: vi.fn(),
}));
vi.mock("../accounts/api", async (original) => ({
  ...(await original<typeof import("../accounts/api")>()),
  accountRequest: fake.invite,
}));
vi.mock("../../lib/supabase", () => ({ db: () => fake }));
const org = "3253abcd-a621-4897-9824-25108da52aef";
const other = "0cfd2da2-f21b-4817-accc-e37ee9d1743d";
const person = "8afc1271-d2da-4919-8e92-fcc9f5d01fdb";
const room = "dfdba1d4-8de6-4d34-a041-c1c710491f7a";
let client: QueryClient;
afterEach(() => {
  cleanup();
  client?.clear();
  vi.clearAllMocks();
});

async function setup(
  path: string,
  view: "classes" | "participants" = "classes",
) {
  await i18n.changeLanguage("de");
  const user = userEvent.setup();
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  fake.from.mockImplementation(() => ({
    select: () => ({
      eq: () => ({
        is: async () => ({ data: [{ organisation_id: org }], error: null }),
      }),
    }),
  }));
  let memberClass: string | null = null;
  let revision = 2;
  fake.rpc.mockImplementation((name: string, args: Record<string, unknown>) => {
    const response = (data: unknown) => ({ data, error: null });
    if (name === "client_organisations")
      return {
        in: (column: string, ids: string[]) => {
          expect(column).toBe("id");
          expect(ids).toEqual([org]);
          return {
            abortSignal: async () =>
              response([{ id: org, name: "Fiktiver Betrieb" }]),
          };
        },
      };
    expect(args.p_organisation_id).toBe(org);
    if (name === "company_class_directory")
      return {
        abortSignal: async () =>
          response({
            classes: [{ id: room, name: "Linux-Gruppe", meeting_url: null }],
            contacts: [],
            contact_id: null,
          }),
      };
    if (name === "company_participant_access")
      return Promise.resolve(
        response({ organisation_id: org, standard_enabled: true }),
      );
    if (name === "set_company_participant_class") {
      expect(args.p_expected_version).toBe(revision);
      revision++;
      memberClass = args.p_class_id as string | null;
      return Promise.resolve(response(null));
    }
    if (name === "company_participants")
      return Promise.resolve(
        response([
          {
            user_id: person,
            luminovia_user_id: "LUM-001",
            display_name: "Mara",
            joined_at: "2026-03-01T10:00:00Z",
            version: revision,
            class_id: memberClass,
            class_name: memberClass ? "Linux-Gruppe" : null,
          },
        ]),
      );
    throw new Error(name);
  });
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[path]}>
        <CompanyLmsDirectory
          actor="actor"
          view={view}
          manageOrganisations={false}
        />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return user;
}

it("opens only a current company and adds and removes an existing active member of the selected class", async () => {
  const user = await setup("/lms?view=classes");
  expect(
    await screen.findByRole("combobox", { name: "Unternehmen" }),
  ).toHaveValue(org);
  await user.selectOptions(
    await screen.findByRole("combobox", { name: "Teilnehmende einer Klasse" }),
    room,
  );
  expect(
    await screen.findByRole("link", {
      name: "Neue Person in diese Klasse einladen",
    }),
  ).toHaveAttribute(
    "href",
    `/lms?view=participants&company=${org}&class=${room}`,
  );
  await user.selectOptions(
    await screen.findByRole("combobox", {
      name: "Person aus dem Unternehmen hinzufügen",
    }),
    person,
  );
  await user.click(screen.getByRole("button", { name: "Der Klasse zuordnen" }));
  const remove = await screen.findByRole("button", {
    name: "Mara aus der Klasse entfernen",
  });
  expect(fake.rpc).toHaveBeenCalledWith("set_company_participant_class", {
    p_organisation_id: org,
    p_user_id: person,
    p_class_id: room,
    p_expected_version: 2,
  });
  await user.click(remove);
  await waitFor(() =>
    expect(
      screen.queryByRole("button", { name: "Mara aus der Klasse entfernen" }),
    ).toBeNull(),
  );
  expect(fake.rpc).toHaveBeenCalledWith("set_company_participant_class", {
    p_organisation_id: org,
    p_user_id: person,
    p_class_id: null,
    p_expected_version: 3,
  });
});
it("never loads a class or roster for a company outside the actor's current memberships", async () => {
  const user = await setup("/lms?view=classes&company=" + other);
  const company = await screen.findByRole("combobox", { name: "Unternehmen" });
  expect(company).toHaveValue("");
  expect(
    screen.queryByRole("combobox", { name: "Teilnehmende einer Klasse" }),
  ).toBeNull();
  expect(fake.rpc.mock.calls.map(([name]) => name)).toEqual([
    "client_organisations",
  ]);
  await user.selectOptions(company, org);
  expect(
    await screen.findByRole("combobox", { name: "Teilnehmende einer Klasse" }),
  ).toBeVisible();
});

it("preselects the invited class only after the current company's directory verifies it", async () => {
  const user = await setup(
    `/lms?view=participants&company=${org}&class=${room}`,
    "participants",
  );
  expect(await screen.findByRole("combobox", { name: "Klasse" })).toHaveValue(
    room,
  );
  fake.invite.mockResolvedValue({ status: "requested" });
  await user.type(
    screen.getByRole("textbox", { name: "Anzeigename" }),
    "Fiktive Person",
  );
  await user.type(
    screen.getByRole("textbox", { name: "E-Mail für Einladung" }),
    "participant@example.invalid",
  );
  await user.click(
    screen.getByRole("button", { name: "Teilnehmende Person einladen" }),
  );
  await waitFor(() =>
    expect(fake.invite).toHaveBeenCalledWith(
      "company-participant-invitations",
      "POST",
      {
        organisation_id: org,
        class_id: room,
        email: "participant@example.invalid",
        display_name: "Fiktive Person",
        idempotency_key: expect.any(String),
      },
    ),
  );
});
it("refuses a stale or foreign class link without offering to invite to an unverified class", async () => {
  await setup(
    `/lms?view=participants&company=${org}&class=${other}`,
    "participants",
  );
  expect(
    await screen.findByText(
      "Diese Klasse ist für dieses Unternehmen nicht verfügbar.",
    ),
  ).toBeVisible();
  expect(
    screen.queryByRole("button", { name: "Teilnehmende Person einladen" }),
  ).toBeNull();
});
