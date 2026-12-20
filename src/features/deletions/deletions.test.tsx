/** UI transport fixtures prove confirmation/retry boundaries, not actual Auth/Storage deletion. */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  act,
  cleanup,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import {
  onlineManager,
  QueryClient,
  QueryClientProvider,
  useQuery,
} from "@tanstack/react-query";
import i18n from "../../lib/i18n";
import { PermanentDeleteAction, PermanentDeletionProvider } from "./deletions";
import {
  deletionAccessQuery,
  deletionPreviewQuery,
  deletionReceiptsQuery,
} from "./api";

const state = vi.hoisted(() => ({
  actor: "actor-a",
  request: vi.fn(),
  rpc: vi.fn(),
}));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: state.actor } } }),
}));
vi.mock("../accounts/api", () => ({ accountRequest: state.request }));
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc: state.rpc }) }));
const preview = {
  plan_id: "plan-a",
  kind: "job",
  id: "job-a",
  label: "Fictional workshop",
  counts: { jobs: 1, job_sessions: 2 },
  blockers: [],
  can_confirm: true,
  expires_at: "2099-01-01T00:00:00Z",
};
const operation = {
  operation_id: "op-a",
  kind: "job",
  id: "job-a",
  status: "pending",
};
let access = { can_admin: true, kinds: ["job", "account", "document"] };
beforeEach(async () => {
  onlineManager.setOnline(true);
  state.actor = "actor-a";
  access = { can_admin: true, kinds: ["job", "account", "document"] };
  Object.defineProperty(navigator, "onLine", {
    value: true,
    configurable: true,
  });
  await i18n.changeLanguage("de");
  state.rpc.mockReset();
  state.request.mockReset().mockImplementation(async (path: string) => {
    if (path === "deletions/access") return access;
    if (path === "deletions/operations") return { items: [] };
    if (path === "deletions/preview") return preview;
    if (path === "deletions/confirm") return operation;
    if (path.startsWith("deletions/operations/"))
      return { ...operation, status: "completed" };
    if (path.startsWith("deletions/resources?"))
      return {
        items: [
          { ...preview, owner_label: "Fictional company", can_delete: true },
        ],
        next_cursor: null,
      };
    throw new Error("unexpected_request");
  });
});
afterEach(() => cleanup());

function setup(
  element = (
    <PermanentDeleteAction kind="job" id="job-a" label="Fictional workshop" />
  ),
) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  const tree = () => (
    <QueryClientProvider client={client}>
      <PermanentDeletionProvider>{element}</PermanentDeletionProvider>
    </QueryClientProvider>
  );
  const view = render(tree());
  return { client, ...view, rerenderActor: () => view.rerender(tree()) };
}

async function open() {
  await userEvent.click(
    await screen.findByRole("button", {
      name: "Endgültig löschen: Fictional workshop",
    }),
  );
  await screen.findByRole("heading", {
    name: /^(Umfang der Löschung|Geplanter Löschumfang)$/,
  });
}

async function acknowledge() {
  await userEvent.click(screen.getByRole("checkbox"));
  await userEvent.type(
    screen.getByRole("textbox", { name: "Zur Bestätigung DELETE eingeben" }),
    "DELETE",
  );
}

const contactId = "e8f97bd5-454a-41f0-8d48-975546a899a1";
const oneReplacement = {
  id: "11414c7f-7c75-4af0-9940-ba628dbad638",
  name: "Fictional replacement",
};
const otherReplacement = {
  id: "2931a54d-e6eb-435f-8384-0bdb67d0664a",
  name: "Fictional alternate",
};
const contactCounts = { course_count: 2, company_default_count: 1 };
const blockedContact = {
  ...preview,
  plan_id: "8a123e5e-2b89-4125-9460-12a11af8d679",
  kind: "organisation_contact",
  id: contactId,
  label: "Fictional contact",
  counts: { "public.organisation_contacts": 1 },
  blockers: [
    { code: "referenced", kind: "private.course_workspace_settings", count: 2 },
    { code: "referenced", kind: "private.company_dispatch_settings", count: 1 },
  ],
  can_confirm: false,
  contact_reassignment: {
    ...contactCounts,
    replacements: [oneReplacement],
    has_more: false,
  },
};
const eligibleContact = {
  ...blockedContact,
  plan_id: "ce7ddcec-bc86-4a46-9791-5064bb6501a3",
  can_confirm: true,
  blockers: [],
  contact_reassignment: undefined,
};

/** The exact same dialog target receives both reviewed previews through the real API adapter. */
async function setupContact(read: () => unknown) {
  access = { can_admin: true, kinds: ["organisation_contact"] };
  const initial = state.request.getMockImplementation()!;
  const readPreview = vi.fn(async () => read());
  state.request.mockImplementation((...args) =>
    args[0] === "deletions/preview"
      ? readPreview()
      : args[0] === "deletions/confirm"
        ? Promise.resolve({
            ...operation,
            kind: "organisation_contact",
            id: contactId,
          })
        : initial(...args),
  );
  const view = setup(
    <PermanentDeleteAction
      kind="organisation_contact"
      id={contactId}
      label={blockedContact.label}
    />,
  );
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", {
      name: /(?:Endgültig löschen|Delete permanently): Fictional contact/,
    }),
  );
  const dialog = within(screen.getByRole("dialog"));
  return { ...view, dialog, readPreview, user };
}

describe("reassigning a referenced organisation contact", () => {
  it("finds another replacement by name under the reviewed plan and still asks separately for deletion", async () => {
    let current: typeof blockedContact | typeof eligibleContact = {
      ...blockedContact,
      contact_reassignment: {
        ...blockedContact.contact_reassignment,
        has_more: true,
      },
    };
    state.rpc.mockImplementation((name: string) => {
      if (name === "deletion_contact_choices")
        return {
          abortSignal: () =>
            Promise.resolve({
              data: { items: [otherReplacement], next_cursor: null },
              error: null,
            }),
        };
      current = eligibleContact;
      return Promise.resolve({ data: contactCounts, error: null });
    });
    const { dialog, user } = await setupContact(() => current);
    const search = await dialog.findByRole("searchbox", {
      name: "Aktive Kontakte nach Namen suchen",
    });
    await user.type(search, "alternate");
    expect(state.rpc).not.toHaveBeenCalled();
    await user.click(dialog.getByRole("button", { name: "Kontakte suchen" }));
    const option = await dialog.findByRole("option", {
      name: otherReplacement.name,
    });
    await user.selectOptions(
      dialog.getByRole("combobox", { name: "Ersatzkontakt" }),
      option,
    );
    expect(state.rpc).toHaveBeenCalledWith("deletion_contact_choices", {
      p_plan_id: blockedContact.plan_id,
      p_search: "alternate",
      p_after_id: null,
    });
    await user.click(
      dialog.getByRole("button", { name: "Zuordnungen übertragen" }),
    );
    expect(state.rpc).toHaveBeenCalledWith("reassign_organisation_contact", {
      p_plan_id: blockedContact.plan_id,
      p_replacement_id: otherReplacement.id,
    });
    expect(await dialog.findByRole("checkbox")).not.toBeChecked();
    expect(state.request).not.toHaveBeenCalledWith(
      "deletions/confirm",
      "POST",
      expect.anything(),
    );
  });

  it("suggests the sole replacement, applies reviewed assignments and waits for fresh deletion consent", async () => {
    let current = blockedContact as
      typeof blockedContact | typeof eligibleContact;
    const { dialog, user, readPreview } = await setupContact(() => current);
    const choice = await dialog.findByRole("combobox", {
      name: "Ersatzkontakt",
    });
    expect(choice).toHaveValue(oneReplacement.id);
    expect(
      dialog.getByText(
        "Betroffene Zuordnungen · Kurse 2 · Standardkontakt für Aufträge 1",
      ),
    ).toBeVisible();
    expect(dialog.getByText("Kurskontakt-Zuordnungen: 2")).toBeVisible();
    expect(dialog.getByText("Standardkontakt für Aufträge: 1")).toBeVisible();
    expect(dialog.queryByRole("checkbox")).toBeNull();
    expect(state.rpc).not.toHaveBeenCalled();
    state.rpc.mockImplementation(async () => {
      current = eligibleContact;
      return { data: contactCounts, error: null };
    });
    await user.click(
      dialog.getByRole("button", { name: "Zuordnungen übertragen" }),
    );
    expect(state.rpc).toHaveBeenCalledExactlyOnceWith(
      "reassign_organisation_contact",
      {
        p_plan_id: blockedContact.plan_id,
        p_replacement_id: oneReplacement.id,
      },
    );
    expect(
      await dialog.findByText(
        /Kontaktzuordnungen aktualisiert · Kurse 2 · Standardkontakt für Aufträge 1/,
      ),
    ).toBeVisible();
    expect(readPreview).toHaveBeenCalledTimes(2);
    expect(dialog.getByRole("checkbox")).not.toBeChecked();
    expect(
      dialog.getByRole("textbox", { name: "Zur Bestätigung DELETE eingeben" }),
    ).toHaveValue("");
    const confirm = dialog.getByRole("button", {
      name: "Jetzt unwiderruflich löschen",
    });
    expect(confirm).toBeDisabled();
    expect(state.request).not.toHaveBeenCalledWith(
      "deletions/confirm",
      "POST",
      expect.anything(),
    );
    await acknowledge();
    await user.click(confirm);
    expect(state.request).toHaveBeenCalledWith("deletions/confirm", "POST", {
      plan_id: eligibleContact.plan_id,
      request_id: expect.any(String),
      confirmation: "DELETE",
    });
  });

  it.each([
    { replacements: [oneReplacement, otherReplacement], has_more: false },
    { replacements: [oneReplacement], has_more: true },
    { replacements: [], has_more: false },
  ])(
    "requires an explicit choice when the candidate data is %j",
    async (candidates) => {
      await i18n.changeLanguage("en");
      let resolved = false;
      const { dialog, user } = await setupContact(() =>
        resolved
          ? eligibleContact
          : {
              ...blockedContact,
              contact_reassignment: { ...contactCounts, ...candidates },
            },
      );
      const choice = await dialog.findByRole("combobox", {
        name: "Replacement contact",
      });
      expect(choice).toHaveValue("");
      expect(
        dialog.getByRole("button", { name: "Transfer assignments" }),
      ).toBeDisabled();
      if (candidates.has_more)
        expect(
          dialog.getByRole("button", { name: "Show more contacts" }),
        ).toBeVisible();
      state.rpc.mockImplementation(async () => {
        resolved = true;
        return { data: contactCounts, error: null };
      });
      await user.selectOptions(
        choice,
        dialog.getByRole("option", {
          name: "Clear assignments without replacement",
        }),
      );
      await user.click(
        dialog.getByRole("button", { name: "Clear assignments" }),
      );
      expect(state.rpc).toHaveBeenCalledExactlyOnceWith(
        "reassign_organisation_contact",
        {
          p_plan_id: blockedContact.plan_id,
          p_replacement_id: null,
        },
      );
      expect(
        await dialog.findByRole("heading", { name: "Deletion impact" }),
      ).toBeVisible();
      expect(dialog.getByRole("checkbox")).not.toBeChecked();
    },
  );

  it("disables stale choices until a new preview is reviewed", async () => {
    let selected = blockedContact;
    const { dialog, user } = await setupContact(() => selected);
    await dialog.findByRole("combobox", { name: "Ersatzkontakt" });
    state.rpc.mockResolvedValue({ data: null, error: { code: "40001" } });
    await user.click(
      dialog.getByRole("button", { name: "Zuordnungen übertragen" }),
    );
    expect(
      await dialog.findByText(
        /Die Zuordnungen oder der Ersatzkontakt haben sich geändert/,
      ),
    ).toBeVisible();
    expect(
      dialog.getByRole("button", { name: "Zuordnungen übertragen" }),
    ).toBeDisabled();
    expect(dialog.queryByRole("checkbox")).toBeNull();
    selected = {
      ...selected,
      plan_id: "4f7ed823-8cec-4f20-a2a5-0819d8b8b559",
      contact_reassignment: {
        ...selected.contact_reassignment,
        replacements: [otherReplacement],
      },
    };
    await user.click(
      dialog.getByRole("button", { name: "Neue Vorschau laden" }),
    );
    expect(
      await dialog.findByRole("combobox", { name: "Ersatzkontakt" }),
    ).toHaveValue(otherReplacement.id);
  });

  it("never exposes saved or stale confirmation UI while fetching or after failed refresh", async () => {
    let finish!: (value: { data: typeof contactCounts; error: null }) => void;
    const pending = new Promise((resolve) => {
      finish = resolve;
    });
    let outcome = "blocked";
    const { dialog, user } = await setupContact(() => {
      if (outcome === "refresh-failed") throw new Error("connection_lost");
      return outcome === "ready" ? eligibleContact : blockedContact;
    });
    state.rpc.mockReturnValue(pending);
    await dialog.findByRole("combobox", { name: "Ersatzkontakt" });
    await user.click(
      dialog.getByRole("button", { name: "Zuordnungen übertragen" }),
    );
    const apply = dialog.getByRole("button", {
      name: "Zuordnungen übertragen",
    });
    expect(apply).toBeDisabled();
    for (const close of dialog.getAllByRole("button", { name: "Schließen" }))
      expect(close).toBeDisabled();
    await user.click(apply);
    expect(state.rpc).toHaveBeenCalledOnce();
    await user.keyboard("{Escape}");
    expect(screen.getByRole("dialog")).toBeVisible();
    outcome = "refresh-failed";
    await act(async () => finish({ data: contactCounts, error: null }));
    expect(
      await dialog.findByRole("button", { name: "Erneut versuchen" }),
    ).toBeVisible();
    expect(dialog.queryByText(/Kontaktzuordnungen aktualisiert/)).toBeNull();
    expect(dialog.queryByRole("checkbox")).toBeNull();
    expect(dialog.queryByRole("combobox")).toBeNull();
    outcome = "ready";
    await user.click(dialog.getByRole("button", { name: "Erneut versuchen" }));
    expect(
      await dialog.findByRole("heading", { name: "Umfang der Löschung" }),
    ).toBeVisible();
    expect(dialog.getByRole("checkbox")).not.toBeChecked();
  });

  it("discards a late reassignment receipt after the signed-in actor changes", async () => {
    let finish!: (value: { data: typeof contactCounts; error: null }) => void;
    state.rpc.mockReturnValue(
      new Promise((resolve) => {
        finish = resolve;
      }),
    );
    const { dialog, user, rerenderActor, readPreview } = await setupContact(
      () => blockedContact,
    );
    await dialog.findByRole("combobox", { name: "Ersatzkontakt" });
    await user.click(
      dialog.getByRole("button", { name: "Zuordnungen übertragen" }),
    );
    state.actor = "actor-b";
    rerenderActor();
    expect(screen.queryByRole("dialog")).toBeNull();
    await act(async () => finish({ data: contactCounts, error: null }));
    expect(readPreview).toHaveBeenCalledOnce();
    expect(screen.queryByText(/Kontaktzuordnungen aktualisiert/)).toBeNull();
  });
});

describe("permanent deletion confirmation", () => {
  it.each(["permission_required", "authentication_required"])(
    "keeps a safe explanation visible when a template preview fails with %s",
    async (reason) => {
      access = { can_admin: false, kinds: ["course_template"] };
      const initial = state.request.getMockImplementation()!;
      state.request.mockImplementation((...args) =>
        args[0] === "deletions/preview"
          ? Promise.reject(new Error(reason))
          : initial(...args),
      );
      setup(
        <PermanentDeleteAction
          kind="course_template"
          id="template-a"
          label="Linux"
        />,
      );
      await userEvent.click(
        await screen.findByRole("button", { name: /löschen: Linux/ }),
      );
      const dialog = within(await screen.findByRole("dialog"));
      expect(
        await dialog.findByText(
          reason === "authentication_required"
            ? /Melde dich erneut an/
            : /Für Kursvorlagen gelten eigene Löschrechte/,
        ),
      ).toBeVisible();
      expect(dialog.queryByRole("textbox")).toBeNull();
      expect(
        state.request.mock.calls.some(([path]) => path === "deletions/confirm"),
      ).toBe(false);
    },
  );
  it("explains linked template runs and suppresses confirmation", async () => {
    access = { can_admin: true, kinds: ["course_template"] };
    const initial = state.request.getMockImplementation()!;
    state.request.mockImplementation((...args) =>
      args[0] === "deletions/preview"
        ? Promise.resolve({
            ...preview,
            kind: "course_template",
            id: "template-a",
            label: "Linux",
            counts: { "public.course_templates": 1 },
            can_confirm: false,
            blockers: [
              { code: "linked", kind: "public.course_runs", count: 2 },
            ],
          })
        : initial(...args),
    );
    setup(
      <PermanentDeleteAction
        kind="course_template"
        id="template-a"
        label="Linux"
      />,
    );
    await userEvent.click(
      await screen.findByRole("button", { name: /löschen: Linux/ }),
    );
    const dialog = within(await screen.findByRole("dialog"));
    expect(
      await dialog.findByText(/Durchführungen verwenden diese Vorlage/),
    ).toBeVisible();
    expect(dialog.queryByRole("textbox")).toBeNull();
  });
  it("hides the reviewed scope but retains recovery when execution is denied", async () => {
    const initial = state.request.getMockImplementation()!;
    state.request.mockImplementation((...args) =>
      args[0] === "deletions/confirm"
        ? Promise.reject(new Error("permission_required"))
        : initial(...args),
    );
    setup();
    await open();
    await acknowledge();
    await userEvent.click(
      screen.getByRole("button", { name: "Jetzt unwiderruflich löschen" }),
    );
    const dialog = within(screen.getByRole("dialog"));
    expect(await dialog.findByText(/ob ein Vorgang offen ist/)).toBeVisible();
    expect(dialog.queryByRole("textbox")).toBeNull();
    expect(dialog.queryByText("Fictional workshop")).toBeNull();
    expect(
      state.request.mock.calls.filter(([path]) => path === "deletions/confirm"),
    ).toHaveLength(1);
    await userEvent.click(
      dialog.getByText("Schließen", { selector: "button" }),
    );
    expect(
      await screen.findByRole("button", { name: /Vorgang erneut prüfen/ }),
    ).toBeVisible();
  });
  it("cancels the exact preview request when the review is dismissed", async () => {
    const request = state.request.getMockImplementation()!;
    let previewSignal: AbortSignal | undefined;
    state.request.mockImplementation((...args) => {
      if (args[0] !== "deletions/preview") return request(...args);
      previewSignal = args[3] as AbortSignal;
      return new Promise(() => {});
    });
    setup();
    const user = userEvent.setup();
    await user.click(
      await screen.findByRole("button", {
        name: "Endgültig löschen: Fictional workshop",
      }),
    );
    const dialog = within(screen.getByRole("dialog"));
    expect(await dialog.findByRole("status")).toHaveTextContent(
      "Der Löschumfang wird geprüft",
    );
    expect(previewSignal?.aborted).toBe(false);
    await user.click(dialog.getAllByRole("button", { name: "Schließen" })[0]);
    await waitFor(() => expect(previewSignal?.aborted).toBe(true));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("shows a verified completion without waiting for a slow active catalogue reload", async () => {
    const catalogueKey = ["course-runs", "actor-a"];
    const loadCatalogue = vi.fn(() => new Promise<string[]>(() => {}));
    function CatalogueObserver() {
      useQuery({
        queryKey: catalogueKey,
        queryFn: loadCatalogue,
        initialData: ["Fictional course"],
        staleTime: Infinity,
      });
      return null;
    }

    const request = state.request.getMockImplementation()!;
    let finish!: (value: typeof operation) => void;
    state.request.mockImplementation((...args) =>
      args[0] === "deletions/confirm"
        ? new Promise<typeof operation>((resolve) => {
            finish = resolve;
          })
        : request(...args),
    );
    const { client } = setup(
      <>
        <CatalogueObserver />
        <PermanentDeleteAction
          kind="job"
          id="job-a"
          label="Fictional workshop"
        />
      </>,
    );
    await open();
    await acknowledge();
    const dialog = within(screen.getByRole("dialog"));
    await userEvent.click(
      dialog.getByRole("button", { name: "Jetzt unwiderruflich löschen" }),
    );
    expect(await dialog.findByRole("status")).toHaveTextContent(
      "Die Löschung wird ausgeführt",
    );
    expect(dialog.queryByText(/wurde vollständig bestätigt/)).toBeNull();

    await act(async () => finish({ ...operation, status: "completed" }));
    expect(
      await dialog.findByText(
        "Die endgültige Löschung wurde vollständig bestätigt.",
      ),
    ).toBeVisible();
    const close = dialog.getAllByRole("button", { name: "Schließen" })[0];
    expect(close).toBeEnabled();
    expect(loadCatalogue).toHaveBeenCalledOnce();
    await userEvent.click(close);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(client.isFetching({ queryKey: catalogueKey })).toBe(1);
    await client.cancelQueries({ queryKey: catalogueKey });
  });

  it("loads operation receipts only after the server grants a deletion scope", async () => {
    access = { can_admin: false, kinds: [] };
    const { client } = setup();
    await waitFor(() =>
      expect(
        client.getQueryData(deletionAccessQuery("actor-a").queryKey),
      ).toEqual(access),
    );
    expect(state.request).not.toHaveBeenCalledWith("deletions/operations");

    access = { can_admin: false, kinds: ["job"] };
    await act(async () => {
      client.setQueryData(deletionAccessQuery("actor-a").queryKey, access);
    });
    await waitFor(() =>
      expect(state.request).toHaveBeenCalledWith("deletions/operations"),
    );
  });
  it.each([
    ["de", "Endgültig löschen", "Richtlinien für gewichtete Kursnoten"],
    ["en", "Delete permanently", "Weighted grading policies"],
  ])(
    "labels unused weighted policy versions in the course preview in %s",
    async (language, action, label) => {
      await i18n.changeLanguage(language);
      access = { can_admin: true, kinds: ["course_run"] };
      const initial = state.request.getMockImplementation()!;
      state.request.mockImplementation((...args) =>
        args[0] === "deletions/preview"
          ? Promise.resolve({
              ...preview,
              kind: "course_run",
              id: "run-a",
              counts: {
                "public.course_runs": 1,
                "private.course_weighted_policies": 2,
              },
            })
          : initial(...args),
      );
      setup(
        <PermanentDeleteAction
          kind="course_run"
          id="run-a"
          label="Fictional workshop"
        />,
      );
      await userEvent.click(
        await screen.findByRole("button", {
          name: `${action}: Fictional workshop`,
        }),
      );
      expect(
        (await screen.findByText(label)).nextElementSibling,
      ).toHaveTextContent("2");
    },
  );

  it.each([
    {
      language: "de",
      action: "Endgültig löschen: Fictional workshop",
      labels: [
        "Konten",
        "Rollenzuordnungen",
        "Erweiterte Profilangaben",
        "Benachrichtigungseinstellungen",
        "Zustellungseinstellungen",
        "Einführungsfortschritt",
        "Verlaufseinträge bleiben ohne Personenzuordnung erhalten",
      ],
      generic: "Einträge",
    },
    {
      language: "en",
      action: "Delete permanently: Fictional workshop",
      labels: [
        "Accounts",
        "Role assignments",
        "Additional profile details",
        "Notification preferences",
        "Delivery preferences",
        "Welcome guide progress",
        "History entries retained without account attribution",
      ],
      generic: "Records",
    },
  ])(
    "shows meaningful positive account impact without zero-count clutter in $language",
    async ({ language, action, labels, generic }) => {
      await i18n.changeLanguage(language);
      const counts = {
        "public.profiles": 1,
        "public.user_roles": 2,
        "public.profile_details": 1,
        "private.notification_preferences": 1,
        "private.delivery_preferences": 1,
        "private.welcome_progress": 1,
        audit_attributions: 3,
        ...Object.fromEntries(
          [
            "public.personal_events",
            "public.lecturer_availability",
            "public.notifications",
            "public.chat_members",
            "public.message_reactions",
            "public.client_organisation_memberships",
            "public.invitation_requests",
            "public.lecturer_topics",
            "public.profile_avatars",
            "private.chat_mention_requests",
            "private.document_organisation",
            "private.saved_job_views",
            "private.attention_preferences",
            "private.announcement_acknowledgements",
            "private.announcement_requests",
            "private.global_event_requests",
            "private.qualification_states",
            "private.qualification_evidence",
            "private.qualification_events",
            "private.qualification_requests",
          ].map((key) => [key, 0]),
        ),
      };
      const initial = state.request.getMockImplementation()!;
      state.request.mockImplementation((...args) =>
        args[0] === "deletions/preview"
          ? Promise.resolve({
              ...preview,
              kind: "account",
              id: "account-a",
              counts,
            })
          : initial(...args),
      );
      const { client } = setup(
        <PermanentDeleteAction
          kind="account"
          id="account-a"
          label="Fictional workshop"
        />,
      );
      await userEvent.click(
        await screen.findByRole("button", { name: action }),
      );
      const dialog = await screen.findByRole("dialog");
      await within(dialog).findByText(labels[0]);
      for (const label of labels)
        expect(within(dialog).getByText(label)).toBeVisible();
      expect(within(dialog).getAllByRole("term")).toHaveLength(7);
      expect(
        within(dialog)
          .getAllByRole("definition")
          .map((element) => element.textContent),
      ).toEqual(["1", "2", "1", "1", "1", "1", "3"]);
      expect(
        within(dialog).queryByText(generic, { exact: true }),
      ).not.toBeInTheDocument();
      expect(
        within(dialog).queryByText("0", { exact: true }),
      ).not.toBeInTheDocument();
      expect(dialog.textContent).not.toMatch(
        /public\.|private\.|notification_preferences|user_roles/,
      );
      expect(
        client.getQueryData(
          deletionPreviewQuery("actor-a", "account", "account-a").queryKey,
        ),
      ).toMatchObject({ counts });
      expect(within(dialog).getByRole("checkbox")).not.toBeChecked();
    },
  );
  it("retains every blocker while hiding only zero impact rows", async () => {
    const initial = state.request.getMockImplementation()!;
    state.request.mockImplementation((...args) =>
      args[0] === "deletions/preview"
        ? Promise.resolve({
            ...preview,
            counts: { "public.jobs": 1, "public.invoices": 0 },
            blockers: [
              { code: "referenced", kind: "public.invoices", count: 2 },
            ],
            can_confirm: false,
          })
        : initial(...args),
    );
    setup();
    await open();
    const dialog = screen.getByRole("dialog");
    expect(within(dialog).getAllByRole("term")).toHaveLength(1);
    expect(within(dialog).getByText("Rechnungen: 2")).toBeVisible();
    expect(within(dialog).queryByRole("checkbox")).not.toBeInTheDocument();
    expect(
      within(dialog).queryByText("0", { exact: true }),
    ).not.toBeInTheDocument();
  });
  it("requires reviewed impact, acknowledgement and exact confirmation before starting; pending is not success", async () => {
    setup();
    await open();
    const button = screen.getByRole("button", {
      name: "Jetzt unwiderruflich löschen",
    });
    expect(button).toBeDisabled();
    expect(screen.getByText("Auftragstermine")).toBeVisible();
    await acknowledge();
    await userEvent.click(button);
    expect(
      await screen.findByText(
        "Löschung läuft noch. Die Bereinigung ist noch nicht vollständig bestätigt.",
        { selector: ".deletion-pending" },
      ),
    ).toBeVisible();
    expect(
      screen.queryByText(
        "Die endgültige Löschung wurde vollständig bestätigt.",
      ),
    ).not.toBeInTheDocument();
    await userEvent.click(
      within(screen.getByRole("dialog")).getByRole("button", {
        name: "Vorgang erneut prüfen / fortsetzen",
      }),
    );
    expect(
      await screen.findByText(
        "Die endgültige Löschung wurde vollständig bestätigt.",
      ),
    ).toBeVisible();
    expect(state.request).toHaveBeenCalledWith(
      "deletions/operations/op-a",
      "POST",
      {},
    );
  });
  it("retains the exact request identity after a lost confirmation response", async () => {
    let confirmations = 0;
    const initial = state.request.getMockImplementation()!;
    state.request.mockImplementation(async (...args) => {
      if (args[0] === "deletions/confirm" && ++confirmations === 1)
        throw new Error("network_lost");
      return initial(...args);
    });
    setup();
    await open();
    await acknowledge();
    await userEvent.click(
      screen.getByRole("button", { name: "Jetzt unwiderruflich löschen" }),
    );
    await screen.findByText(/Die Anfrage konnte nicht bestätigt werden/);
    await userEvent.click(
      within(screen.getByRole("dialog")).getByRole("button", {
        name: "Vorgang erneut prüfen / fortsetzen",
      }),
    );
    await waitFor(() => expect(confirmations).toBe(2));
    const calls = state.request.mock.calls.filter(
      ([path]) => path === "deletions/confirm",
    );
    expect(calls[0][2]).toEqual(calls[1][2]);
    expect(calls[0][2]).toMatchObject({
      plan_id: "plan-a",
      confirmation: "DELETE",
    });
  });
  it("shows blockers and never offers confirmation for a protected dependency", async () => {
    const initial = state.request.getMockImplementation()!;
    state.request.mockImplementation((...args) =>
      args[0] === "deletions/preview"
        ? Promise.resolve({
            ...preview,
            can_confirm: false,
            blockers: [
              { code: "referenced", kind: "public.invoices", count: 1 },
            ],
          })
        : initial(...args),
    );
    setup();
    await open();
    expect(screen.getByText("Rechnungen: 1")).toBeVisible();
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    expect(
      state.request.mock.calls.some(([path]) => path === "deletions/confirm"),
    ).toBe(false);
  });

  it("names signed class log blockers and teaching outline links in the deletion scope", async () => {
    const initial = state.request.getMockImplementation()!;
    state.request.mockImplementation((...args) =>
      args[0] === "deletions/preview"
        ? Promise.resolve({
            ...preview,
            counts: { "private.course_teaching_outlines": 1 },
            can_confirm: false,
            blockers: [
              {
                code: "referenced",
                kind: "private.course_lesson_log_versions",
                count: 2,
              },
              {
                code: "referenced",
                kind: "private.course_exam_settings",
                count: 1,
              },
              {
                code: "referenced",
                kind: "private.new_course_record",
                count: 3,
              },
            ],
          })
        : initial(...args),
    );
    setup();
    await open();
    expect(screen.getByText("Klausurplanung: 1")).toBeVisible();
    expect(
      screen.getByText("Verknüpfte Daten (new_course_record): 3"),
    ).toBeVisible();
    expect(screen.getByText("Signierte Klassenbuchfassungen: 2")).toBeVisible();
    expect(screen.getByText("Zuordnungen zum roten Faden")).toBeVisible();
  });

  it("puts the actual attendance blocker before a course draft's proposed impact", async () => {
    const label = "Fictional cloud course";
    let blocked = true;
    access = { can_admin: true, kinds: ["course_run"] };
    const initial = state.request.getMockImplementation()!;
    state.request.mockImplementation((...args) =>
      args[0] === "deletions/preview"
        ? Promise.resolve({
            ...preview,
            kind: "course_run",
            id: "course-a",
            label,
            counts: {
              "public.course_runs": 1,
              "public.course_sessions": 9,
              "private.course_workspace_settings": 1,
              "private.training_offer_creator_drafts": 7,
            },
            can_confirm: !blocked,
            blockers: blocked
              ? [
                  {
                    code: "referenced",
                    kind: "private.course_attendance",
                    count: 1,
                  },
                ]
              : [],
          })
        : initial(...args),
    );
    setup(
      <PermanentDeleteAction kind="course_run" id="course-a" label={label} />,
    );
    await userEvent.click(
      await screen.findByRole("button", {
        name: `Endgültig löschen: ${label}`,
      }),
    );
    const dialog = within(screen.getByRole("dialog"));
    const blocker = await dialog.findByRole("alert");
    const impact = dialog.getByRole("heading", {
      name: "Geplanter Löschumfang",
    });
    expect(
      blocker.compareDocumentPosition(impact) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    expect(within(blocker).getByText("Anwesenheitseinträge: 1")).toBeVisible();
    expect(
      within(blocker).queryByText(/Auftragsentwürfe|Kurskontakt|Kurstermine/),
    ).not.toBeInTheDocument();
    expect(dialog.getByText("Kurskontakt-Zuordnungen")).toBeVisible();
    expect(dialog.getByText("Auftragsentwürfe")).toBeVisible();
    expect(dialog.queryByRole("checkbox")).not.toBeInTheDocument();
    blocked = false;
    await userEvent.click(
      dialog.getByRole("button", { name: "Neue Vorschau laden" }),
    );
    expect(
      await dialog.findByRole("heading", { name: "Umfang der Löschung" }),
    ).toBeVisible();
    expect(dialog.getByRole("checkbox")).not.toBeChecked();
    expect(
      dialog.getByRole("button", { name: "Jetzt unwiderruflich löschen" }),
    ).toBeDisabled();
  });
  it("requires a fresh explicit review after a changed-scope rejection", async () => {
    const initial = state.request.getMockImplementation()!;
    state.request.mockImplementation((...args) =>
      args[0] === "deletions/confirm"
        ? Promise.reject(new Error("deletion_conflict"))
        : initial(...args),
    );
    setup();
    await open();
    await acknowledge();
    await userEvent.click(
      screen.getByRole("button", { name: "Jetzt unwiderruflich löschen" }),
    );
    await screen.findByText(/Die Anfrage konnte nicht bestätigt werden/);
    expect(
      screen.getByRole("button", { name: "Jetzt unwiderruflich löschen" }),
    ).toBeDisabled();
    await userEvent.click(
      screen.getByRole("button", { name: "Neue Vorschau laden" }),
    );
    await screen.findByText("Umfang der Löschung");
    expect(screen.getByRole("checkbox")).not.toBeChecked();
    expect(screen.getByRole("textbox")).toHaveValue("");
    expect(
      state.request.mock.calls.filter(([path]) => path === "deletions/confirm"),
    ).toHaveLength(1);
  });
  it("does not lose an uncertain confirmation retry when its dialog is closed", async () => {
    const initial = state.request.getMockImplementation()!;
    state.request.mockImplementation((...args) =>
      args[0] === "deletions/confirm"
        ? Promise.reject(new Error("connection_lost"))
        : initial(...args),
    );
    setup();
    await open();
    await acknowledge();
    await userEvent.click(
      screen.getByRole("button", { name: "Jetzt unwiderruflich löschen" }),
    );
    await screen.findByText(/Die Anfrage konnte nicht bestätigt werden/);
    await userEvent.click(
      within(screen.getByRole("dialog")).getAllByRole("button", {
        name: "Schließen",
      })[1],
    );
    await userEvent.click(
      screen.getByRole("button", {
        name: "Vorgang erneut prüfen / fortsetzen",
      }),
    );
    await userEvent.click(
      within(screen.getByRole("dialog")).getByRole("button", {
        name: "Vorgang erneut prüfen / fortsetzen",
      }),
    );
    await waitFor(() =>
      expect(
        state.request.mock.calls.filter(
          ([path]) => path === "deletions/confirm",
        ),
      ).toHaveLength(2),
    );
    const confirmations = state.request.mock.calls.filter(
      ([path]) => path === "deletions/confirm",
    );
    expect(confirmations[0][2]).toEqual(confirmations[1][2]);
  });
  it("closes and discards a reviewed draft immediately after capability loss", async () => {
    const { client } = setup();
    await open();
    await acknowledge();
    access = { can_admin: false, kinds: [] };
    await act(async () => {
      await client.cancelQueries({
        queryKey: deletionAccessQuery("actor-a").queryKey,
      });
      client.setQueryData(deletionAccessQuery("actor-a").queryKey, {
        can_admin: false,
        kinds: [],
      });
    });
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    expect(
      screen.queryByRole("button", { name: /Endgültig löschen:/ }),
    ).not.toBeInTheDocument();
    expect(
      screen.getByText(/keine Berechtigung für diesen Löschbereich/),
    ).toBeVisible();
    expect(screen.queryByText("Fictional workshop")).toBeNull();
  });
  it("does not carry a confirmation into another actor", async () => {
    const view = setup();
    await open();
    await acknowledge();
    state.actor = "actor-b";
    view.rerenderActor();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(
      state.request.mock.calls.some(([path]) => path === "deletions/confirm"),
    ).toBe(false);
  });
  it("closes the dialog when current operation-list authority is revoked", async () => {
    const { client } = setup();
    await open();
    const initial = state.request.getMockImplementation()!;
    state.request.mockImplementation((...args) =>
      args[0] === "deletions/operations"
        ? Promise.reject(new Error("permission_required"))
        : initial(...args),
    );
    await act(async () => {
      await client.refetchQueries({
        queryKey: deletionReceiptsQuery("actor-a").queryKey,
      });
    });
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
  });
  it("keeps pending cleanup reachable after closing its dialog", async () => {
    setup();
    await open();
    await acknowledge();
    await userEvent.click(
      screen.getByRole("button", { name: "Jetzt unwiderruflich löschen" }),
    );
    await screen.findByText("Vorgang: op-a", { selector: ".muted" });
    await userEvent.click(
      within(screen.getByRole("dialog")).getAllByRole("button", {
        name: "Schließen",
      })[1],
    );
    await userEvent.click(
      screen.getByRole("button", {
        name: "Vorgang erneut prüfen / fortsetzen",
      }),
    );
    expect(screen.getByRole("dialog")).toBeVisible();
    expect(
      within(screen.getByRole("dialog")).queryByRole("textbox"),
    ).not.toBeInTheDocument();
  });
  it("recovers a pending server operation after a fresh browser session", async () => {
    const initial = state.request.getMockImplementation()!;
    state.request.mockImplementation((...args) =>
      args[0] === "deletions/operations"
        ? Promise.resolve({ items: [operation] })
        : initial(...args),
    );
    setup(<p>Fresh session</p>);
    await userEvent.click(
      await screen.findByRole("button", {
        name: "Vorgang erneut prüfen / fortsetzen",
      }),
    );
    const dialog = screen.getByRole("dialog");
    expect(within(dialog).getByText("Vorgang: op-a")).toBeVisible();
    expect(
      state.request.mock.calls.some(([path]) => path === "deletions/preview"),
    ).toBe(false);
    await userEvent.click(
      within(dialog).getByRole("button", {
        name: "Vorgang erneut prüfen / fortsetzen",
      }),
    );
    expect(
      await screen.findByText(
        "Die endgültige Löschung wurde vollständig bestätigt.",
      ),
    ).toBeVisible();
  });
  it("rejects expired previews without sending confirmation and requires a fresh review", async () => {
    const initial = state.request.getMockImplementation()!;
    state.request.mockImplementation((...args) =>
      args[0] === "deletions/preview"
        ? Promise.resolve({ ...preview, expires_at: "2020-01-01T00:00:00Z" })
        : initial(...args),
    );
    setup();
    await open();
    await acknowledge();
    await userEvent.click(
      screen.getByRole("button", { name: "Jetzt unwiderruflich löschen" }),
    );
    expect(
      await screen.findByText(/Die Vorschau ist abgelaufen/),
    ).toBeVisible();
    expect(
      state.request.mock.calls.some(([path]) => path === "deletions/confirm"),
    ).toBe(false);
  });
  it("disables irreversible actions when offline", async () => {
    setup();
    await open();
    await acknowledge();
    await act(async () => {
      Object.defineProperty(navigator, "onLine", {
        value: false,
        configurable: true,
      });
      window.dispatchEvent(new Event("offline"));
    });
    expect(
      screen.getByRole("button", { name: "Jetzt unwiderruflich löschen" }),
    ).toBeDisabled();
  });
  it.each([
    {
      language: "de",
      action: "Endgültig löschen",
      title: "Auftrag endgültig löschen",
      impact: "Umfang der Löschung",
      records: "E-Mail-Vorgänge zur Auftragsveröffentlichung",
      acknowledgement:
        "Ich habe den Umfang geprüft und möchte diesen Auftrag samt den aufgeführten Daten endgültig löschen.",
      irreversible:
        "Diese Löschung ist unwiderruflich. Es gibt keinen Papierkorb und keine Wiederherstellung.",
    },
    {
      language: "en",
      action: "Delete permanently",
      title: "Permanently delete job",
      impact: "Deletion impact",
      records: "Job publication email records",
      acknowledgement:
        "I reviewed the impact and want to permanently delete this job and the listed records.",
      irreversible:
        "This deletion is irreversible. There is no trash or restore.",
    },
  ])(
    "names the job and its confirmed deletion scope in $language",
    async ({
      language,
      action,
      title,
      impact,
      records,
      acknowledgement,
      irreversible,
    }) => {
      await i18n.changeLanguage(language);
      const initial = state.request.getMockImplementation()!;
      state.request.mockImplementation((...args) =>
        args[0] === "deletions/preview"
          ? Promise.resolve({
              ...preview,
              counts: {
                ...preview.counts,
                "private.course_offer_mail_publications": 1,
              },
            })
          : initial(...args),
      );
      setup();
      await userEvent.click(
        await screen.findByRole("button", {
          name: `${action}: Fictional workshop`,
        }),
      );
      const dialog = within(await screen.findByRole("dialog", { name: title }));
      expect(await dialog.findByText(impact)).toBeVisible();
      expect(dialog.getByText(records).nextElementSibling).toHaveTextContent(
        "1",
      );
      expect(
        dialog.getByRole("checkbox", { name: acknowledgement }),
      ).toBeVisible();
      expect(dialog.getByText(irreversible)).toBeVisible();
    },
  );
});
