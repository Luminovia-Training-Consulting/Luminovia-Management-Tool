/** Verify class and participant changes stay inside the current company. */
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
import { MemoryRouter, useLocation, useSearchParams } from "react-router-dom";
import i18n from "../../lib/i18n";
import { CompanyLmsDirectory } from "./company-lms-directory";
import {
  companyLmsMemberContextQuery,
  type CompanyLmsMemberContext,
} from "./company-lms-member-context";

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
const classMember = "5a1f49fd-d693-4f4d-a703-2d2856925133";
const room = "dfdba1d4-8de6-4d34-a041-c1c710491f7a";
const newRoom = "184a7748-d470-4417-a26a-5bac2a49db60";
const course = "9c03e9cd-5ad6-4f4a-9c2a-ffdb41d7aeb7";
let client: QueryClient;
afterEach(() => {
  cleanup();
  client?.clear();
  vi.clearAllMocks();
});

/** Match the portal's view switch while keeping a class or filter change in the same view. */
function DirectoryRoute({ staff }: { staff: boolean }) {
  const { pathname, search, hash } = useLocation();
  const [params] = useSearchParams();
  const requested = params.get("view");
  const view =
    requested === "participants"
      ? "participants"
      : requested === "instructorRatings"
        ? "ratings"
        : "classes";
  return (
    <>
      <output data-testid="directory-location">
        {pathname + search + hash}
      </output>
      <CompanyLmsDirectory
        key={view}
        actor="actor"
        view={view}
        manageOrganisations={staff}
      />
    </>
  );
}

async function setup(
  path: string,
  {
    staff = false,
    memberships = [org],
    projected = [{ id: org, name: "Fiktiver Betrieb" }],
    waitForProjection,
    cachedCompany,
    onScopedRead,
  }: {
    staff?: boolean;
    memberships?: string[];
    projected?: { id: string; name: string }[];
    waitForProjection?: Promise<void>;
    cachedCompany?: { id: string; name: string };
    onScopedRead?: (name: string, company: string) => void;
  } = {},
) {
  await i18n.changeLanguage("de");
  const user = userEvent.setup();
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  if (cachedCompany) {
    const cachedContext: CompanyLmsMemberContext = {
      state: "company",
      company: cachedCompany,
    };
    client.setQueryData<CompanyLmsMemberContext>(
      companyLmsMemberContextQuery("actor").queryKey,
      () => cachedContext,
    );
  }
  fake.from.mockImplementation((table: string) => {
    if (staff) {
      expect(table).toBe("organisations");
      const staffCollection = {
        select: () => staffCollection,
        is: () => staffCollection,
        order: () => staffCollection,
        range: () => staffCollection,
        abortSignal: async () => ({ data: projected, error: null }),
      };
      return staffCollection;
    }
    expect(table).toBe("client_organisation_memberships");
    return {
      select: () => ({
        eq: (column: string, value: string) => {
          expect([column, value]).toEqual(["user_id", "actor"]);
          return {
            is: async (column: string, value: null) => {
              expect([column, value]).toEqual(["removed_at", null]);
              return {
                data: memberships.map((organisation_id) => ({
                  organisation_id,
                })),
                error: null,
              };
            },
          };
        },
      }),
    };
  });
  let memberClass: string | null = null;
  let revision = 2;
  const classRows = [
    { id: room, name: "Linux-Gruppe", meeting_url: null as string | null },
  ];
  const classDirectory = () => ({
    classes: classRows,
    contacts: [],
    contact_id: null,
  });
  fake.rpc.mockImplementation((name: string, args: Record<string, unknown>) => {
    const response = (data: unknown) => ({ data, error: null });
    if (name === "organisation_directory") {
      if (args.p_lookup === "memberships") {
        expect(args.user).toBe("actor");
        const result = Promise.resolve(
          response(memberships.map((organisation_id) => ({ organisation_id }))),
        );
        return Object.assign(result, { abortSignal: () => result });
      }
      if (args.p_lookup === "companies") {
        const sorted = [...projected].sort((a, b) =>
          a.id < b.id ? -1 : a.id > b.id ? 1 : 0,
        );
        const result = Promise.resolve(
          response(
            args.after
              ? sorted.filter(({ id }) => id > String(args.after))
              : sorted,
          ),
        );
        return Object.assign(result, { abortSignal: () => result });
      }
    }
    if (name === "installation_capabilities")
      return {
        abortSignal: async () =>
          response({ edition: "internal", lms_available: true }),
      };
    if (name === "client_organisations")
      return {
        in: (column: string, ids: string[]) => {
          expect(column).toBe("id");
          expect(ids).toEqual(memberships);
          return {
            abortSignal: async () => {
              await waitForProjection;
              return response(projected);
            },
          };
        },
      };
    const company = args.p_organisation_id as string;
    onScopedRead?.(name, company);
    expect(projected.some(({ id }) => id === company)).toBe(true);
    if (!staff) expect(memberships).toContain(company);
    if (name === "course_instructor_rating_overview")
      return { abortSignal: async () => response([]) };
    if (name === "company_lms_activation")
      return Promise.resolve(
        response({
          entitled: true,
          active: false,
          delegated: true,
          can_delegate: false,
          version: 3,
        }),
      );
    if (name === "company_class_directory")
      return { abortSignal: async () => response(classDirectory()) };
    if (name === "save_company_dispatch_class") {
      expect(args.p_class_id).toBeNull();
      classRows.push({
        id: newRoom,
        name: String(args.p_name),
        meeting_url: String(args.p_meeting_url),
      });
      return Promise.resolve(response(classDirectory()));
    }
    if (name === "company_participant_assignable_courses")
      return {
        abortSignal: async () =>
          response({
            items: [
              {
                run_id: course,
                title: "Fiktiver Einstiegskurs",
                starts_at: "2030-01-19T10:00:00Z",
                ends_at: "2030-01-19T12:00:00Z",
                time_zone: "Europe/Berlin",
              },
            ],
            has_more: false,
          }),
      };
    if (name === "assign_company_participant_courses")
      return Promise.resolve(response({ enrolled: [course], unchanged: [] }));
    if (name === "company_participant_overview")
      return {
        abortSignal: async () => response({ items: [], has_more: false }),
      };
    if (name === "company_participant_access")
      return Promise.resolve(
        response({ organisation_id: company, standard_enabled: true }),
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
            class_name:
              classRows.find(({ id }) => id === memberClass)?.name ?? null,
          },
          {
            user_id: classMember,
            luminovia_user_id: "LUM-002",
            display_name: "Kim",
            joined_at: "2026-03-01T10:00:00Z",
            version: 1,
            class_id: room,
            class_name: "Linux-Gruppe",
          },
        ]),
      );
    throw new Error(name);
  });
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[path]}>
        <DirectoryRoute staff={staff} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return user;
}

it("opens only a current company and adds and removes an existing active member of the selected class", async () => {
  const user = await setup("/lms?view=classes");
  expect(
    await screen.findByText("Unternehmen: Fiktiver Betrieb"),
  ).toBeVisible();
  expect(screen.queryByRole("combobox", { name: "Unternehmen" })).toBeNull();
  const navigation = screen.getByRole("navigation", {
    name: "Unternehmen: Fiktiver Betrieb",
  });
  expect(navigation.querySelector('[aria-current="page"]')).toHaveTextContent(
    "Klassen",
  );
  expect(
    screen.getByRole("link", { name: "Zu den Teilnehmenden" }),
  ).toHaveAttribute("href", "/lms?view=participants");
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
    `/lms?view=participants&class=${room}&action=invite`,
  );
  const candidates = screen.getByRole("searchbox", {
    name: /Für Klassenwechsel/,
  });
  await user.type(candidates, "LUM-002");
  expect(
    screen.queryByRole("option", { name: /Mara/ }),
  ).not.toBeInTheDocument();
  expect(
    screen.getByText("Für diese Suche ist niemand zum Zuordnen verfügbar."),
  ).toBeVisible();
  await user.clear(candidates);
  await user.type(candidates, "LUM-001");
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
  expect(
    screen.queryByRole("searchbox", { name: /Für Klassenwechsel/ }),
  ).toBeNull();
  await user.click(remove);
  await waitFor(() =>
    expect(
      screen.queryByRole("button", { name: "Mara aus der Klasse entfernen" }),
    ).toBeNull(),
  );
  expect(
    screen.getByRole("heading", { name: "Klassenliste · Linux-Gruppe" }),
  ).toHaveFocus();
  expect(fake.rpc).toHaveBeenCalledWith("set_company_participant_class", {
    p_organisation_id: org,
    p_user_id: person,
    p_class_id: null,
    p_expected_version: 3,
  });
  expect(
    await screen.findByRole("searchbox", { name: /Für Klassenwechsel/ }),
  ).toHaveValue("");
});
it("repairs a foreign company URL before loading the pinned company and clears its dependent class and action", async () => {
  const scopedReads = vi.fn((_name: string, company: string) => {
    expect(company).toBe(org);
    expect(screen.getByTestId("directory-location")).toHaveTextContent(
      "/lms?view=participants",
    );
    expect(screen.getByTestId("directory-location")).not.toHaveTextContent(
      "&company=",
    );
    expect(screen.getByTestId("directory-location")).not.toHaveTextContent(
      "&class=",
    );
    expect(screen.getByTestId("directory-location")).not.toHaveTextContent(
      "&action=",
    );
  });
  await setup(
    `/lms?view=participants&company=${other}&class=${room}&action=invite#company-class-roster`,
    {
      onScopedRead: scopedReads,
    },
  );
  expect(
    await screen.findByText("Unternehmen: Fiktiver Betrieb"),
  ).toBeVisible();
  expect(screen.queryByRole("combobox", { name: "Unternehmen" })).toBeNull();
  expect(
    await screen.findByRole("combobox", { name: "Nach Klasse filtern" }),
  ).toHaveValue("");
  expect(await screen.findByRole("combobox", { name: "Klasse" })).toHaveValue(
    "",
  );
  expect(
    screen.getByRole("textbox", { name: "Anzeigename" }),
  ).not.toHaveFocus();
  expect(scopedReads).toHaveBeenCalledWith("company_participants", org);
  expect(scopedReads.mock.calls.every(([, company]) => company === org)).toBe(
    true,
  );
});

it.each(["classes", "participants", "instructorRatings"])(
  "fails closed in %s for multiple active memberships even with a valid company URL",
  async (view) => {
    await setup(`/lms?view=${view}&company=${org}&class=${room}`, {
      memberships: [org, other],
      projected: [
        { id: org, name: "Erster Betrieb" },
        { id: other, name: "Zweiter Betrieb" },
      ],
    });
    expect(
      await screen.findByText(/mehreren aktiven Unternehmen/),
    ).toBeVisible();
    expect(screen.queryByRole("combobox", { name: "Unternehmen" })).toBeNull();
    expect(screen.getByTestId("directory-location").textContent).toBe(
      `/lms?view=${view}`,
    );
    expect(fake.rpc.mock.calls.map(([name]) => name)).toEqual([
      "organisation_directory",
      "client_organisations",
    ]);
  },
);

it("keeps all company controls unavailable when the current account has no membership", async () => {
  await setup(`/lms?view=classes&company=${org}`, { memberships: [] });
  expect(
    await screen.findByText("Für dieses Konto ist kein Unternehmen verfügbar."),
  ).toBeVisible();
  expect(screen.queryByRole("combobox", { name: "Unternehmen" })).toBeNull();
  expect(fake.rpc.mock.calls).toEqual([
    ["organisation_directory", { p_lookup: "memberships", user: "actor" }],
  ]);
});

it("uses the only current membership for ratings and drops extra company projection rows", async () => {
  await setup(`/lms?view=instructorRatings&company=${other}`, {
    projected: [
      { id: org, name: "Fiktiver Betrieb" },
      { id: other, name: "Nicht zugeordnet" },
    ],
  });
  expect(
    await screen.findByText("Unternehmen: Fiktiver Betrieb"),
  ).toBeVisible();
  expect(screen.queryByText("Nicht zugeordnet")).toBeNull();
  await waitFor(() =>
    expect(fake.rpc).toHaveBeenCalledWith("course_instructor_rating_overview", {
      p_organisation_id: org,
    }),
  );
});

it("waits for the current membership projection and never mounts cached company data", async () => {
  let finishProjection!: () => void;
  const waitForProjection = new Promise<void>((resolve) => {
    finishProjection = resolve;
  });
  await setup("/lms?view=classes", {
    memberships: [org, other],
    cachedCompany: { id: other, name: "Alte Zuordnung" },
    waitForProjection,
  });
  await waitFor(() =>
    expect(fake.rpc).toHaveBeenCalledWith("client_organisations"),
  );
  expect(screen.queryByText("Unternehmen: Alte Zuordnung")).toBeNull();
  expect(fake.rpc.mock.calls.map(([name]) => name)).toEqual([
    "organisation_directory",
    "client_organisations",
  ]);
  finishProjection();
  expect(
    await screen.findByText("Unternehmen: Fiktiver Betrieb"),
  ).toBeVisible();
  await waitFor(() =>
    expect(fake.rpc).toHaveBeenCalledWith("company_class_directory", {
      p_organisation_id: org,
    }),
  );
});

it("preserves staff company switching and scopes its generated links", async () => {
  const user = await setup(`/lms?view=classes&company=${org}`, {
    staff: true,
    projected: [
      { id: org, name: "Erster Betrieb" },
      { id: other, name: "Zweiter Betrieb" },
    ],
  });
  const choice = await screen.findByRole("combobox", { name: "Unternehmen" });
  expect(choice).toHaveValue(org);
  await user.selectOptions(choice, other);
  expect(choice).toHaveValue(other);
  expect(
    await screen.findByRole("link", { name: "Zu den Teilnehmenden" }),
  ).toHaveAttribute("href", `/lms?view=participants&company=${other}`);
  expect(fake.rpc).toHaveBeenCalledWith("company_class_directory", {
    p_organisation_id: other,
  });
  expect(fake.rpc).not.toHaveBeenCalledWith("client_organisations");
});

it("preselects the invited class only after the current company's directory verifies it", async () => {
  const user = await setup(
    `/lms?view=participants&company=${org}&class=${room}`,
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
  await setup(`/lms?view=participants&company=${org}&class=${other}`);
  expect(
    await screen.findByText(
      "Diese Klasse ist für dieses Unternehmen nicht verfügbar.",
    ),
  ).toBeVisible();
  expect(
    screen.queryByRole("button", { name: "Teilnehmende Person einladen" }),
  ).toBeNull();
  expect(fake.rpc).not.toHaveBeenCalledWith(
    "company_participants",
    expect.anything(),
  );
});

it("creates a class and offers course enrolment and invitations even when Premium is paused", async () => {
  const user = await setup("/lms?view=classes");
  expect(await screen.findByText("Premium pausiert")).toBeVisible();
  expect(
    screen.queryByRole("button", { name: "Premium-Funktionen aktivieren" }),
  ).not.toBeInTheDocument();
  await user.click(
    await screen.findByRole("button", { name: "Klasse anlegen" }),
  );
  const form = screen.getByRole("form", { name: "Klasse anlegen" });
  await user.type(within(form).getByLabelText("Klassenname"), "Fiktive Klasse");
  await user.type(
    within(form).getByLabelText("Standard-Meetinglink"),
    "https://meet.example.invalid/class",
  );
  await user.click(within(form).getByRole("button", { name: "Speichern" }));
  expect(
    await screen.findByRole("button", {
      name: "Klasse bearbeiten: Fiktive Klasse",
    }),
  ).toBeVisible();
  await user.selectOptions(
    screen.getByLabelText("Teilnehmende einer Klasse"),
    newRoom,
  );
  expect(
    await screen.findByText(
      "Dieser Klasse sind noch keine Teilnehmenden zugeordnet.",
    ),
  ).toBeVisible();
});

it("starts invitation and opens direct course enrolment without fetching the participant's activity first", async () => {
  const user = await setup("/lms?view=participants");
  await user.click(
    await screen.findByRole("button", { name: "Neue Person einladen" }),
  );
  expect(screen.getByRole("textbox", { name: "Anzeigename" })).toHaveFocus();
  await user.click(
    screen.getByRole("button", { name: "Kurse zuweisen · Mara" }),
  );
  const enrolment = await screen.findByRole("dialog", {
    name: "Kurse zuweisen · Mara",
  });
  expect(within(enrolment).getByRole("searchbox")).toHaveFocus();
  const courseOption = await within(enrolment).findByRole("checkbox", {
    name: /Fiktiver Einstiegskurs/,
  });
  await user.click(courseOption);
  await user.click(within(enrolment).getByText("Ausgewählte Kurse (1)"));
  await user.click(
    within(enrolment).getByRole("button", {
      name: "Fiktiver Einstiegskurs aus Auswahl entfernen",
    }),
  );
  expect(courseOption).toHaveFocus();
  await user.click(courseOption);
  expect(fake.rpc).not.toHaveBeenCalledWith(
    "company_participant_overview",
    expect.anything(),
  );
  await user.click(
    within(enrolment).getByRole("button", { name: /in 1 Kurs einschreiben/i }),
  );
  await waitFor(() =>
    expect(fake.rpc).toHaveBeenCalledWith(
      "assign_company_participant_courses",
      {
        p_organisation_id: org,
        p_user_id: person,
        p_run_ids: [course],
      },
    ),
  );
});

it("opens a class roster from the class card and keeps that class when moving to enrolment", async () => {
  const user = await setup("/lms?view=classes");
  const openRoster = await screen.findByRole("link", {
    name: "Klassenliste öffnen: Linux-Gruppe",
  });
  expect(openRoster).toHaveAttribute(
    "href",
    `/lms?view=classes&class=${room}#company-class-roster`,
  );
  expect(fake.rpc).not.toHaveBeenCalledWith(
    "company_participants",
    expect.anything(),
  );
  await user.tab();
  openRoster.focus();
  await user.keyboard("{Enter}");
  const rosterTitle = await screen.findByRole("heading", {
    name: "Klassenliste · Linux-Gruppe",
  });
  expect(rosterTitle).toHaveFocus();
  expect(
    await screen.findByRole("button", { name: "Kim aus der Klasse entfernen" }),
  ).toBeVisible();
  expect(
    screen.queryByRole("button", { name: "Mara aus der Klasse entfernen" }),
  ).not.toBeInTheDocument();

  await user.click(
    screen.getByRole("link", { name: "Teilnehmende dieser Klasse verwalten" }),
  );
  const filter = await screen.findByRole("combobox", {
    name: "Nach Klasse filtern",
  });
  expect(filter).toHaveValue(room);
  expect(screen.getByRole("article", { name: "Kim" })).toBeVisible();
  expect(
    screen.queryByRole("article", { name: "Mara" }),
  ).not.toBeInTheDocument();
  expect(
    screen.getByRole("button", { name: "Kurse zuweisen · Kim" }),
  ).toBeVisible();
  expect(screen.getByText("1 von 2 Teilnehmenden")).toBeVisible();
  expect(screen.getByRole("link", { name: "Zu den Klassen" })).toHaveAttribute(
    "href",
    `/lms?view=classes&class=${room}`,
  );
});

it("opens a verified class invitation directly and composes class and name filters without altering the draft", async () => {
  const user = await setup(`/lms?view=classes&company=${org}&class=${room}`);
  await user.click(
    await screen.findByRole("link", {
      name: "Neue Person in diese Klasse einladen",
    }),
  );
  const inviteName = await screen.findByRole("textbox", {
    name: "Anzeigename",
  });
  expect(inviteName).toHaveFocus();
  await user.type(inviteName, "Fiktiver Neuzugang");
  const inviteClass = screen.getByRole("combobox", {
    name: "Klasse",
  });
  const filter = screen.getByRole("combobox", { name: "Nach Klasse filtern" });
  const search = screen.getByRole("searchbox", {
    name: /Teilnehmende nach Name/,
  });
  expect(inviteClass).toHaveValue(room);
  await user.type(search, "Mara");
  expect(
    screen.queryByRole("article", { name: "Mara" }),
  ).not.toBeInTheDocument();
  await user.selectOptions(filter, "unassigned");
  expect(screen.getByRole("article", { name: "Mara" })).toBeVisible();
  expect(
    screen.queryByRole("article", { name: "Kim" }),
  ).not.toBeInTheDocument();
  expect(inviteName).toHaveValue("Fiktiver Neuzugang");
  expect(inviteClass).toHaveValue(room);
  expect(filter).toHaveFocus();
});
