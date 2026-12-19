/** Mocked component/adapter regressions for support. Real authentication, PostgreSQL, scanner and browser acceptance are exercised by the separate isolated integration suites. */
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryRouter,
  MemoryRouter,
  Route,
  RouterProvider,
  Routes,
} from "react-router-dom";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import { SupportDeskPage } from "./support";
import { uploadDocument } from "../files/api";
import {
  newTicketSchema,
  supportError,
  type SupportContext,
  type SupportTicket,
} from "./api";

const state = vi.hoisted(() => ({
  rpc: vi.fn(),
  online: true,
  actor: "11111111-1111-4111-8111-111111111111",
}));
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc: state.rpc }) }));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: state.actor } } }),
}));
vi.mock("../../lib/online", () => ({
  useOnline: () => state.online,
  requireOnline: () => {
    if (!state.online) throw Error("offline");
  },
}));
vi.mock("../files/api", () => ({
  acceptedFiles: ".pdf,.txt",
  saveDownload: vi.fn(),
  uploadDocument: vi.fn(),
}));
const id = "22222222-2222-4222-8222-222222222222";
const context: SupportContext = {
  can_manage: false,
  staff: [],
  report: [],
  courses: [],
  claims: [],
  organisations: [],
};
const ticket: SupportTicket = {
  id,
  title: "Fictional <script>literal</script>",
  description: "Expected a fictional page",
  category: "technical",
  status: "open",
  priority: "normal",
  version: 1,
  requester_name: "Fictional Lecturer",
  assigned_name: null,
  assigned_to: null,
  created_at: "2026-11-16T01:00:00Z",
  updated_at: "2026-11-16T01:00:00Z",
  mine: true,
  can_manage: false,
  can_reopen: false,
  course_run_id: null,
  claim_id: null,
  organisation_id: null,
  resolved_at: null,
  closed_at: null,
  messages: [],
  events: [
    {
      id: "33333333-3333-4333-8333-333333333333",
      actor_name: "Fictional Lecturer",
      action: "created",
      reason: "",
      previous_status: null,
      new_status: null,
      created_at: "2026-11-16T01:00:00Z",
    },
  ],
  attachments: [],
};
let activeTicket = ticket;
let activeContext = context;
const clients: QueryClient[] = [];

function response(data: unknown, error: unknown = null) {
  return Object.assign(Promise.resolve({ data, error }), {
    abortSignal() {
      return this;
    },
  });
}

function mount(path = `/support/${id}`) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  clients.push(client);
  const element = () => (
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[path]}>
        <Routes>
          <Route path="support" element={<SupportDeskPage />} />
          <Route path="support/:id" element={<SupportDeskPage />} />
          <Route
            path="admin/platform/support"
            element={<SupportDeskPage staff />}
          />
          <Route
            path="admin/platform/support/:id"
            element={<SupportDeskPage staff />}
          />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>
  );
  return { ...render(element()), client, element };
}

/** Capture a deliberate write while allowing existing scoped reads to proceed. */
function holdWrite(name: string) {
  const current = state.rpc.getMockImplementation()!;
  let resolve!: (result: unknown) => void;
  const pending = new Promise((finish) => {
    resolve = finish;
  });
  state.rpc.mockImplementation((method, ...args) =>
    method === name ? pending : current(method, ...args),
  );
  return resolve;
}

beforeEach(async () => {
  state.online = true;
  activeTicket = structuredClone(ticket);
  activeContext = structuredClone(context);
  state.rpc.mockReset();
  state.rpc.mockImplementation((name) =>
    response(
      name === "support_context"
        ? activeContext
        : name === "support_ticket"
          ? activeTicket
          : name === "support_inbox"
            ? { items: [], has_more: false, next_cursor: null }
            : id,
    ),
  );
  await i18n.changeLanguage("de");
});
afterEach(() => {
  cleanup();
  for (const client of clients) client.clear();
  clients.length = 0;
  vi.restoreAllMocks();
});

describe("connected private support desk", () => {
  it("loads the personal inbox independently of the ticket form context", async () => {
    const original = state.rpc.getMockImplementation()!;
    let finish!: (value: unknown) => void;
    const contextRequest = new Promise((resolve) => {
      finish = resolve;
    });
    state.rpc.mockImplementation((name, ...args) =>
      name === "support_context"
        ? Object.assign(contextRequest, { abortSignal: () => contextRequest })
        : original(name, ...args),
    );
    mount("/support");
    expect(
      await screen.findByText("Hier sind noch keine Supporttickets."),
    ).toBeVisible();
    expect(state.rpc).not.toHaveBeenCalledWith("support_context");

    const user = userEvent.setup();
    await user.click(
      screen.getByRole("button", { name: "Supportticket erstellen" }),
    );
    const dialog = within(screen.getByRole("dialog"));
    expect(
      state.rpc.mock.calls.filter(([name]) => name === "support_context"),
    ).toHaveLength(1);
    expect(dialog.getByRole("status")).toBeInTheDocument();

    await act(async () => finish({ data: null, error: { code: "503" } }));
    expect(await dialog.findByRole("alert")).toBeInTheDocument();
    await user.click(dialog.getByRole("button", { name: "Schließen" }));
    expect(
      screen.getByText("Hier sind noch keine Supporttickets."),
    ).toBeVisible();
    expect(
      state.rpc.mock.calls.filter(([name]) => name === "support_inbox"),
    ).toHaveLength(1);
  });

  it("clears an applied filter and its cursor when navigating to the unfiltered inbox", async () => {
    const original = state.rpc.getMockImplementation()!;
    state.rpc.mockImplementation((name, params) =>
      name === "support_inbox"
        ? response({
            items: [
              {
                ...ticket,
                title: params.p_before_id
                  ? "Fictional later page"
                  : "Fictional first page",
              },
            ],
            has_more: !params.p_before_id,
            next_cursor: params.p_before_id
              ? null
              : { id, at: ticket.updated_at },
          })
        : original(name, params),
    );
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    clients.push(client);
    const router = createMemoryRouter(
      [{ path: "/support", element: <SupportDeskPage /> }],
      { initialEntries: ["/support?q=Printer&status=in_progress"] },
    );
    render(
      <QueryClientProvider client={client}>
        <RouterProvider router={router} />
      </QueryClientProvider>,
    );
    const user = userEvent.setup();
    await user.click(
      await screen.findByRole("button", { name: "Ältere Tickets" }),
    );
    await screen.findByRole("link", { name: "Fictional later page" });
    await act(() => router.navigate("/support"));
    expect(
      await screen.findByRole("link", { name: "Fictional first page" }),
    ).toBeVisible();
    expect(state.rpc).toHaveBeenLastCalledWith(
      "support_inbox",
      expect.objectContaining({
        p_search: "",
        p_status: "",
        p_before_id: null,
      }),
    );
    await user.click(screen.getByText("Filter", { exact: true }));
    expect(screen.getByRole("searchbox")).toHaveValue("");
    expect(screen.getByRole("combobox", { name: "Status" })).toHaveValue("");
  });

  it("renders authored text literally and withholds staff-only actions from ordinary requesters", async () => {
    const { container } = mount();
    expect(
      await screen.findByRole("heading", { name: ticket.title }),
    ).toBeInTheDocument();
    expect(container.querySelector("script")).toBeNull();
    expect(
      screen.queryByRole("button", { name: "Interne Notiz schreiben" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Status ändern" }),
    ).not.toBeInTheDocument();
    expect(state.rpc).toHaveBeenCalledWith("support_ticket", {
      p_ticket_id: id,
    });
  });
  it("retains the unsent reply after a server conflict and rebinds it only after review", async () => {
    mount();
    await screen.findByRole("heading", { name: ticket.title });
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: "Antwort schreiben" }));
    const dialog = within(screen.getByRole("dialog"));
    await user.type(dialog.getByLabelText("Nachricht"), "A fictional reply");
    activeTicket = {
      ...activeTicket,
      version: 2,
      status: "in_progress",
      messages: [
        {
          id,
          author_name: "Fictional Support",
          body: "A newer visible reply",
          internal: false,
          created_at: ticket.created_at,
        },
      ],
    };
    const current = state.rpc.getMockImplementation()!;
    state.rpc.mockImplementation((name, payload) =>
      name === "update_support_ticket" && payload.p_expected_version === 1
        ? response(null, { code: "40001" })
        : current(name, payload),
    );
    const send = dialog.getByRole("button", { name: "Antwort senden" });
    await user.click(send);
    expect(state.rpc).toHaveBeenCalledWith(
      "update_support_ticket",
      expect.objectContaining({
        p_expected_version: 1,
        p_action: "reply",
        p_payload: { body: "A fictional reply" },
      }),
    );
    expect(
      await dialog.findByText(/Dieses Ticket wurde geändert/),
    ).toBeInTheDocument();
    expect(dialog.getByLabelText("Nachricht")).toHaveValue("A fictional reply");
    expect(send).toBeDisabled();
    await user.click(
      dialog.getByRole("button", { name: "Bestätigten Stand neu laden" }),
    );
    expect(await dialog.findByText("A newer visible reply")).toBeVisible();
    expect(dialog.getByText("In Bearbeitung", { exact: true })).toBeVisible();
    expect(send).toBeDisabled();
    await user.click(
      dialog.getByRole("button", { name: "Aktuellen Stand geprüft" }),
    );
    expect(dialog.getByLabelText("Nachricht")).toHaveValue("A fictional reply");
    await user.click(send);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    const writes = state.rpc.mock.calls.filter(
      ([name]) => name === "update_support_ticket",
    );
    expect(writes.map(([, input]) => input.p_expected_version)).toEqual([1, 2]);
    expect(writes[1]?.[1].p_request_id).not.toEqual(
      writes[0]?.[1].p_request_id,
    );
    expect(writes[1]?.[1].p_payload).toEqual({ body: "A fictional reply" });
  });

  it("prevents sending a retained draft when the confirmed ticket has been closed", async () => {
    const { client } = mount();
    const user = userEvent.setup();
    await user.click(
      await screen.findByRole("button", { name: "Antwort schreiben" }),
    );
    const dialog = within(screen.getByRole("dialog"));
    await user.type(
      dialog.getByLabelText("Nachricht"),
      "Draft written while open",
    );
    activeTicket = { ...activeTicket, status: "closed", version: 2 };
    await act(() =>
      client.invalidateQueries({
        queryKey: ["support-ticket", state.actor, id],
      }),
    );
    expect(
      await dialog.findByText(
        /Aktion ist beim aktuellen Ticketstand nicht verfügbar/,
      ),
    ).toBeVisible();
    expect(
      dialog.getByRole("button", { name: "Antwort senden" }),
    ).toBeDisabled();
    expect(dialog.getByLabelText("Nachricht")).toHaveValue(
      "Draft written while open",
    );
    expect(state.rpc).not.toHaveBeenCalledWith(
      "update_support_ticket",
      expect.anything(),
    );
  });
  it("never renders retained ticket contents after a current server denial", async () => {
    mount();
    await screen.findByRole("heading", { name: ticket.title });
    state.rpc.mockImplementation((name) =>
      name === "support_ticket"
        ? response(null, { code: "42501" })
        : response(activeContext),
    );
    await userEvent
      .setup()
      .click(
        screen.getByRole("button", { name: "Bestätigten Stand neu laden" }),
      );
    await waitFor(() =>
      expect(
        screen.queryByRole("heading", { name: ticket.title }),
      ).not.toBeInTheDocument(),
    );
    expect(screen.getByRole("alert")).toHaveTextContent(/keinen Zugriff/);
  });
  it("redacts previously loaded staff data immediately when context loses its capability", async () => {
    activeContext = { ...context, can_manage: true };
    activeTicket = {
      ...ticket,
      can_manage: true,
      messages: [
        {
          id,
          author_name: "Fictional Support",
          body: "Restricted staff text",
          internal: true,
          created_at: ticket.created_at,
        },
      ],
    } as typeof ticket;
    const { client } = mount();
    expect(
      await screen.findByText("Restricted staff text"),
    ).toBeInTheDocument();
    activeContext = context;
    await act(() =>
      client.invalidateQueries({ queryKey: ["support-context", state.actor] }),
    );
    await waitFor(() =>
      expect(
        screen.queryByText("Restricted staff text"),
      ).not.toBeInTheDocument(),
    );
    expect(screen.getByRole("alert")).toHaveTextContent(/keinen Zugriff/);
  });
  it("retains ticket draft through language changes and does not navigate on an unconfirmed create", async () => {
    mount("/support");
    const user = userEvent.setup();
    await user.click(
      await screen.findByRole("button", { name: "Supportticket erstellen" }),
    );
    await user.type(screen.getByLabelText("Betreff"), "Fictional subject");
    await user.type(
      screen.getByLabelText("Problem und erwartetes Ergebnis"),
      "Fictional reproduction",
    );
    await act(() => i18n.changeLanguage("en"));
    expect(screen.getByLabelText("Subject")).toHaveValue("Fictional subject");
    let finish!: (value: unknown) => void;
    const pending = new Promise((resolve) => {
      finish = resolve;
    });
    state.rpc.mockImplementation((name) =>
      name === "create_support_ticket" ? pending : response(activeContext),
    );
    await user.click(screen.getByRole("button", { name: "Submit ticket" }));
    expect(screen.getByRole("button", { name: "Submitting…" })).toBeDisabled();
    expect(screen.getByLabelText("Subject")).toHaveValue("Fictional subject");
    await act(async () => finish({ data: null, error: { code: "42501" } }));
    expect(
      await screen.findByText(/current account does not have access/),
    ).toBeInTheDocument();
  });
  it("keeps the new-ticket dialog open and accepts only one write while creation is pending", async () => {
    const finish = holdWrite("create_support_ticket");
    mount("/support");
    const user = userEvent.setup();
    await user.click(
      await screen.findByRole("button", { name: "Supportticket erstellen" }),
    );
    const dialog = within(screen.getByRole("dialog"));
    await user.type(dialog.getByLabelText("Betreff"), "Fictional subject");
    await user.type(
      dialog.getByLabelText("Problem und erwartetes Ergebnis"),
      "Fictional reproduction",
    );
    await user.click(dialog.getByRole("button", { name: "Ticket absenden" }));
    const close = dialog.getByRole("button", { name: "Schließen" });
    expect(close).toBeDisabled();
    await user.keyboard("{Escape}");
    await act(async () => {
      fireEvent.submit(dialog.getByLabelText("Betreff").closest("form")!);
    });
    expect(dialog.getByLabelText("Betreff")).toHaveValue("Fictional subject");
    expect(
      state.rpc.mock.calls.filter(([name]) => name === "create_support_ticket"),
    ).toHaveLength(1);
    expect(screen.queryByRole("heading", { name: ticket.title })).toBeNull();

    await act(async () => finish({ data: id, error: null }));
    expect(
      await screen.findByRole("heading", { name: ticket.title }),
    ).toBeVisible();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("does not leave the current page when a ticket finishes creating after navigation", async () => {
    const finish = holdWrite("create_support_ticket");
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    clients.push(client);
    const router = createMemoryRouter(
      [
        { path: "/support", element: <SupportDeskPage /> },
        { path: "/support/:id", element: <SupportDeskPage /> },
        { path: "/elsewhere", element: <h1>Another page</h1> },
      ],
      { initialEntries: ["/support"] },
    );
    render(
      <QueryClientProvider client={client}>
        <RouterProvider router={router} />
      </QueryClientProvider>,
    );
    const user = userEvent.setup();
    await user.click(
      await screen.findByRole("button", { name: "Supportticket erstellen" }),
    );
    const dialog = within(screen.getByRole("dialog"));
    await user.type(dialog.getByLabelText("Betreff"), "Fictional subject");
    await user.type(
      dialog.getByLabelText("Problem und erwartetes Ergebnis"),
      "Fictional reproduction",
    );
    await user.click(dialog.getByRole("button", { name: "Ticket absenden" }));
    await waitFor(() => expect(client.isMutating()).toBe(1));

    await act(() => router.navigate("/elsewhere"));
    expect(screen.queryByRole("dialog")).toBeNull();
    await act(async () => finish({ data: id, error: null }));
    await waitFor(() => expect(client.isMutating()).toBe(0));
    expect(router.state.location.pathname).toBe("/elsewhere");
    expect(screen.getByRole("heading", { name: "Another page" })).toBeVisible();
  });

  it("keeps the reviewed reply open and non-dismissible while the update is pending", async () => {
    const finish = holdWrite("update_support_ticket");
    mount();
    await screen.findByRole("heading", { name: ticket.title });
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: "Antwort schreiben" }));
    const dialog = within(screen.getByRole("dialog"));
    const draft = dialog.getByLabelText("Nachricht");
    await user.type(draft, "A delayed fictional reply");
    await user.click(dialog.getByRole("button", { name: "Antwort senden" }));
    expect(dialog.getByRole("button", { name: "Schließen" })).toBeDisabled();
    await user.keyboard("{Escape}");
    await act(async () => {
      fireEvent.submit(draft.closest("form")!);
    });
    expect(draft).toHaveValue("A delayed fictional reply");
    expect(
      state.rpc.mock.calls.filter(([name]) => name === "update_support_ticket"),
    ).toHaveLength(1);

    activeTicket = { ...activeTicket, version: 2 };
    await act(async () => finish({ data: id, error: null }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("disables business mutations and file transfers while offline", async () => {
    const view = mount();
    await screen.findByRole("heading", { name: ticket.title });
    state.online = false;
    view.rerender(view.element());
    expect(
      screen.getByRole("button", { name: "Antwort schreiben" }),
    ).toBeDisabled();
    expect(
      screen.getByRole("button", { name: "Datei auswählen" }),
    ).toBeDisabled();
    expect(
      state.rpc.mock.calls.some(([name]) => name === "update_support_ticket"),
    ).toBe(false);
  });
  it("distinguishes no tickets from no matches and puts focus back on the cleared search", async () => {
    mount("/support");
    expect(
      await screen.findByText("Hier sind noch keine Supporttickets."),
    ).toBeVisible();
    const user = userEvent.setup();
    const filter = screen.getByText("Filter", { exact: true });
    expect(filter.closest("details")).not.toHaveAttribute("open");
    await user.click(filter);
    const search = screen.getByRole("searchbox");
    await user.type(search, "Fictional outage");
    await user.click(screen.getByRole("button", { name: "Filter anwenden" }));
    expect(
      await screen.findByText("Keine Tickets passen zu deiner Suche."),
    ).toBeVisible();
    expect(state.rpc).toHaveBeenLastCalledWith("support_inbox", {
      p_scope: "own",
      p_search: "Fictional outage",
      p_status: "",
      p_before_at: null,
      p_before_id: null,
      p_limit: 40,
    });
    await user.click(search);
    await user.keyboard("{Escape}");
    expect(filter).toHaveFocus();
    await user.click(
      screen.getByRole("button", { name: "Filter zurücksetzen" }),
    );
    await waitFor(() => {
      expect(search).toHaveValue("");
      expect(search).toHaveFocus();
    });
    expect(
      await screen.findByText("Hier sind noch keine Supporttickets."),
    ).toBeVisible();
  });

  it("switches staff queue with the applied search and returns to the same queue after opening a ticket", async () => {
    activeContext = { ...context, can_manage: true };
    activeTicket = {
      ...ticket,
      can_manage: true,
      priority: "urgent",
      status: "waiting_for_user",
    };
    const current = state.rpc.getMockImplementation()!;
    state.rpc.mockImplementation((name, params) =>
      name === "support_inbox" && params.p_status === "waiting_for_user"
        ? response({
            items: [activeTicket],
            has_more: false,
            next_cursor: null,
          })
        : current(name, params),
    );
    mount("/admin/platform/support?q=Fictional");
    const queues = within(
      await screen.findByRole("group", { name: "Support-Warteschlangen" }),
    );
    expect(
      queues.getByRole("button", { name: "Offen und in Bearbeitung" }),
    ).toHaveAttribute("aria-pressed", "true");
    const user = userEvent.setup();
    await user.click(
      queues.getByRole("button", { name: "Warten auf Rückmeldung" }),
    );
    const subject = await screen.findByRole("link", { name: ticket.title });
    expect(subject.closest("li")).toHaveAttribute("data-tone", "amber");
    expect(within(subject.closest("li")!).getByText("Dringend")).toBeVisible();
    expect(state.rpc).toHaveBeenLastCalledWith(
      "support_inbox",
      expect.objectContaining({
        p_scope: "staff",
        p_search: "Fictional",
        p_status: "waiting_for_user",
        p_before_at: null,
        p_before_id: null,
      }),
    );
    await user.click(subject);
    await user.click(
      await screen.findByRole("link", { name: "Supporttickets" }),
    );
    expect(
      await screen.findByRole("button", { name: "Warten auf Rückmeldung" }),
    ).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByText("Suche nach „Fictional“")).toBeVisible();
  });

  it("reports an empty staff queue without presenting the queue choice as a search filter", async () => {
    activeContext = { ...context, can_manage: true };
    mount("/admin/platform/support");
    const user = userEvent.setup();
    await user.click(
      await screen.findByRole("button", { name: "Warten auf Rückmeldung" }),
    );
    expect(
      await screen.findByText("In dieser Warteschlange gibt es keine Tickets."),
    ).toBeVisible();
    expect(
      screen.getByText("Filter", { exact: true }).closest("summary"),
    ).toHaveTextContent(/^Filter$/);
    expect(
      screen.queryByRole("button", { name: "Filter zurücksetzen" }),
    ).toBeNull();
  });

  it("reviews competing support links and submits changes and deliberate removals only", async () => {
    const originalCourse = {
      id: "44444444-4444-4444-8444-444444444444",
      label: "Fictional original course",
    };
    const latestCourse = {
      id: "55555555-5555-4555-8555-555555555555",
      label: "Fictional concurrently selected course",
    };
    const draftCourse = {
      id: "66666666-6666-4666-8666-666666666666",
      label: "Fictional course chosen in the draft",
    };
    const originalCompany = {
      id: "77777777-7777-4777-8777-777777777777",
      label: "Fictional original company",
    };
    const latestCompany = {
      id: "88888888-8888-4888-8888-888888888888",
      label: "Fictional concurrently selected company",
    };
    const originalClaim = {
      id: "99999999-9999-4999-8999-999999999999",
      label: "Fictional original assignment",
    };
    activeContext = {
      ...context,
      can_manage: true,
      courses: [originalCourse, latestCourse, draftCourse],
      claims: [originalClaim],
      organisations: [originalCompany, latestCompany],
    };
    activeTicket = {
      ...ticket,
      can_manage: true,
      course_run_id: originalCourse.id,
      claim_id: originalClaim.id,
      organisation_id: originalCompany.id,
    };
    const { client } = mount(`/admin/platform/support/${id}`);
    const user = userEvent.setup();
    await user.click(
      await screen.findByRole("button", { name: "Verknüpfungen (optional)" }),
    );
    const dialog = within(screen.getByRole("dialog"));
    const course = dialog.getByRole("combobox", { name: "Kursdurchlauf" });
    const company = dialog.getByRole("combobox", { name: "Unternehmen" });
    const claim = dialog.getByRole("combobox", { name: "Auftragszuweisung" });
    const save = dialog.getByRole("button", { name: "Speichern" });
    expect(save).toBeDisabled();
    await user.selectOptions(course, draftCourse.id);
    await user.selectOptions(claim, "");

    // Another manager changes both resources while this form is open.
    await act(async () => {
      activeTicket = {
        ...activeTicket,
        version: 2,
        course_run_id: latestCourse.id,
        organisation_id: latestCompany.id,
      };
      await client.invalidateQueries({
        queryKey: ["support-ticket", state.actor, id],
      });
    });
    const review = within(
      await dialog.findByRole("group", { name: "Aktuelle Verknüpfungen" }),
    );
    expect(review.getByText(latestCourse.label)).toBeVisible();
    expect(review.getByText(latestCompany.label)).toBeVisible();
    expect(course).toHaveValue(draftCourse.id);
    expect(save).toBeDisabled();
    expect(state.rpc).not.toHaveBeenCalledWith(
      "update_support_ticket",
      expect.anything(),
    );
    await user.click(
      dialog.getByRole("button", {
        name: "Meine Änderungen an den Verknüpfungen beibehalten",
      }),
    );
    expect(course).toHaveValue(draftCourse.id);
    expect(company).toHaveValue(latestCompany.id);
    await user.click(save);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(state.rpc).toHaveBeenCalledWith(
      "update_support_ticket",
      expect.objectContaining({
        p_action: "links",
        p_expected_version: 2,
        p_payload: {
          partial: true,
          course_run_id: draftCourse.id,
          claim_id: null,
        },
      }),
    );
  });

  it("selects the current staff member for assignment before explicitly saving", async () => {
    activeContext = {
      ...context,
      can_manage: true,
      staff: [{ id: state.actor, name: "Fictional Support" }],
    };
    activeTicket = { ...ticket, can_manage: true };
    mount(`/admin/platform/support/${id}`);
    const user = userEvent.setup();
    await user.click(
      await screen.findByRole("button", { name: "Ticket zuweisen" }),
    );
    const dialog = within(screen.getByRole("dialog"));
    const save = dialog.getByRole("button", { name: "Speichern" });
    expect(save).toBeDisabled();
    await user.click(dialog.getByRole("button", { name: "Mich auswählen" }));
    expect(dialog.getByLabelText("Verantwortlicher Support")).toHaveValue(
      state.actor,
    );
    expect(state.rpc).not.toHaveBeenCalledWith(
      "update_support_ticket",
      expect.anything(),
    );
    await user.click(save);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(state.rpc).toHaveBeenCalledWith(
      "update_support_ticket",
      expect.objectContaining({
        p_action: "assign",
        p_expected_version: 1,
        p_payload: { user_id: state.actor },
      }),
    );
  });

  it("returns to the previous cursor instead of jumping to the first page", async () => {
    const ids = [
      id,
      "22222222-2222-4222-8222-222222222223",
      "22222222-2222-4222-8222-222222222224",
    ];
    state.rpc.mockImplementation((name, params) => {
      if (name !== "support_inbox") return response(activeContext);
      const page = ids.indexOf(params.p_before_id) + 1;
      return response({
        items: [
          { ...ticket, id: ids[page], title: `Fictional page ${page + 1}` },
        ],
        has_more: page < 2,
        next_cursor: page < 2 ? { id: ids[page], at: ticket.updated_at } : null,
      });
    });
    mount("/support");
    const user = userEvent.setup();
    for (const page of [1, 2]) {
      expect(
        await screen.findByRole("link", { name: `Fictional page ${page}` }),
      ).toBeVisible();
      await user.click(screen.getByRole("button", { name: "Ältere Tickets" }));
    }
    expect(
      await screen.findByRole("link", { name: "Fictional page 3" }),
    ).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Neuere Tickets" }));
    expect(
      await screen.findByRole("link", { name: "Fictional page 2" }),
    ).toBeVisible();
  });

  it("lets staff review the file and audience before starting a scoped upload", async () => {
    activeContext = { ...context, can_manage: true };
    activeTicket = { ...ticket, can_manage: true };
    const upload = vi.mocked(uploadDocument);
    upload.mockReset();
    upload.mockRejectedValueOnce(new Error("Fictional failure"));
    mount();
    await screen.findByRole("heading", { name: ticket.title });
    const user = userEvent.setup();
    const chooser = screen.getByLabelText("Datei auswählen", {
      selector: "input",
    });
    const file = new File(["Fictional trace"], "trace.txt", {
      type: "text/plain",
    });
    await user.upload(chooser, file);
    expect(screen.getByText(file.name)).toBeVisible();
    expect(
      screen.getByText(
        "Sichtbar für die anfragende Person und berechtigtes Supportpersonal",
      ),
    ).toBeVisible();
    await user.click(
      screen.getByRole("checkbox", { name: "Nur intern anhängen" }),
    );
    expect(
      screen.getByText("Nur für berechtigtes Supportpersonal sichtbar"),
    ).toBeVisible();
    expect(upload).not.toHaveBeenCalled();
    await user.click(
      screen.getByRole("button", { name: "Dateiauswahl entfernen" }),
    );
    expect(screen.queryByText(file.name)).not.toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Datei auswählen" }),
    ).toHaveFocus();
    await user.upload(chooser, file);
    await user.click(
      screen.getByRole("button", { name: "Geprüften Anhang hochladen" }),
    );
    await screen.findByText(/Der Anhang wurde nicht bestätigt/);
    expect(upload).toHaveBeenCalledTimes(1);
    expect(screen.getByText(file.name)).toBeVisible();
  });

  it("keeps a selected attachment across ticket updates and links a confirmed upload without uploading it again", async () => {
    const documentId = "44444444-4444-4444-8444-444444444444";
    const upload = vi.mocked(uploadDocument);
    upload.mockReset();
    upload.mockResolvedValue({
      id: documentId,
    } as Awaited<ReturnType<typeof uploadDocument>>);
    const { client } = mount();
    await screen.findByRole("heading", { name: ticket.title });
    const user = userEvent.setup();
    const file = new File(["Fictional trace"], "retained-trace.txt", {
      type: "text/plain",
    });
    await user.upload(
      screen.getByLabelText("Datei auswählen", { selector: "input" }),
      file,
    );
    await act(() => {
      activeTicket = {
        ...activeTicket,
        version: 2,
        title: "Fictional updated ticket",
      };
      return client.invalidateQueries({
        queryKey: ["support-ticket", state.actor, id],
      });
    });
    await screen.findByRole("heading", { name: activeTicket.title });
    expect(screen.getByText(file.name)).toBeVisible();
    expect(upload).not.toHaveBeenCalled();

    const links = vi
      .fn()
      .mockImplementationOnce(() => response(null, { code: "40001" }))
      .mockImplementationOnce(() => response(id));
    state.rpc.mockImplementation((name, args) => {
      if (name === "update_support_ticket") return links(args);
      if (name === "support_ticket") return response(activeTicket);
      return response(activeContext);
    });
    await user.click(
      screen.getByRole("button", { name: "Geprüften Anhang hochladen" }),
    );
    await screen.findByText(/Dieses Ticket wurde geändert/);
    expect(upload).toHaveBeenCalledTimes(1);
    expect(links).toHaveBeenNthCalledWith(
      1,
      expect.objectContaining({
        p_action: "attach",
        p_expected_version: 2,
        p_payload: { document_id: documentId, internal: false },
      }),
    );

    activeTicket = {
      ...activeTicket,
      version: 3,
      title: "Fictional reviewed ticket",
    };
    const actions = within(screen.getByRole("alert").parentElement!);
    await user.click(
      actions.getByRole("button", { name: "Bestätigten Stand neu laden" }),
    );
    await screen.findByRole("heading", { name: activeTicket.title });
    expect(screen.getByText(file.name)).toBeVisible();
    await user.click(
      screen.getByRole("button", { name: "Geprüften Anhang verknüpfen" }),
    );
    await waitFor(() => expect(links).toHaveBeenCalledTimes(2));
    expect(upload).toHaveBeenCalledTimes(1);
    expect(links).toHaveBeenNthCalledWith(
      2,
      expect.objectContaining({
        p_action: "attach",
        p_expected_version: 3,
        p_payload: { document_id: documentId, internal: false },
      }),
    );
    expect(links.mock.calls[1][0].p_request_id).not.toBe(
      links.mock.calls[0][0].p_request_id,
    );
    await waitFor(() =>
      expect(screen.queryByText(file.name)).not.toBeInTheDocument(),
    );
  });

  it("validates payload types and reports conflicts without treating denials as successes", () => {
    const base = {
      title: "  fictional  ",
      description: "  expected  ",
      category: "general",
      course_run_id: "",
      claim_id: "",
      organisation_id: "",
    };
    expect(newTicketSchema.parse(base).title).toBe("fictional");
    expect(newTicketSchema.safeParse({ ...base, title: " " }).success).toBe(
      false,
    );
    expect(
      newTicketSchema.safeParse({ ...base, course_run_id: "forged" }).success,
    ).toBe(false);
    expect(supportError({ code: "40001" })).toBe("conflict");
    expect(supportError({ code: "PT409" })).toBe("conflict");
    expect(supportError({ code: "42501" })).toBe("denied");
    expect(supportError({ code: "54000" })).toBe("rateLimit");
  });
});

it("opens a personal ticket without waiting for the support option directory", async () => {
  const finish = holdWrite("support_context");
  const pending = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation((name, ...args) => {
    const result = pending(name, ...args);
    return name === "support_context"
      ? Object.assign(result, { abortSignal: () => result })
      : result;
  });
  mount();
  try {
    expect(await screen.findByText("Expected a fictional page")).toBeVisible();
    expect(state.rpc).not.toHaveBeenCalledWith("support_context");
  } finally {
    await act(async () => finish({ data: context, error: null }));
  }
});

describe("permanent support ticket deletion", () => {
  it("hides the delete button from ordinary requesters", async () => {
    mount(`/support/${id}`);
    await screen.findByRole("heading", { name: ticket.title });
    expect(
      screen.queryByRole("button", { name: "Ticket endgültig löschen" }),
    ).not.toBeInTheDocument();
  });

  it("validates reason length before calling update_support_ticket and deletes for staff/admin", async () => {
    activeContext = { ...context, can_manage: true };
    activeTicket = { ...ticket, mine: false, can_manage: true, version: 2 };
    const { client } = mount(`/admin/platform/support/${id}`);
    const invalidateSpy = vi.spyOn(client, "invalidateQueries");
    const user = userEvent.setup();
    await user.click(
      await screen.findByRole("button", { name: "Ticket endgültig löschen" }),
    );
    const dialog = within(screen.getByRole("dialog"));
    const reason = dialog.getByLabelText(/Begründung/);
    await user.type(reason, "  ab  ");
    await user.click(dialog.getByRole("button", { name: "Endgültig löschen" }));
    expect(
      await dialog.findByText(
        "Die Begründung muss mindestens 5 Zeichen lang sein.",
      ),
    ).toBeVisible();
    expect(state.rpc).not.toHaveBeenCalledWith(
      "update_support_ticket",
      expect.anything(),
    );

    await user.clear(reason);
    await user.type(reason, "Duplicate test ticket");
    await user.click(dialog.getByRole("button", { name: "Endgültig löschen" }));
    await waitFor(() =>
      expect(state.rpc).toHaveBeenCalledWith("update_support_ticket", {
        p_ticket_id: id,
        p_action: "delete",
        p_payload: { reason: "Duplicate test ticket" },
        p_expected_version: 2,
        p_request_id: expect.stringMatching(/^[0-9a-f-]{36}$/i),
      }),
    );
    expect(
      await screen.findByRole("heading", { name: "Supporttickets" }),
    ).toBeVisible();
    expect(invalidateSpy).toHaveBeenCalledWith({
      queryKey: ["support-tickets", state.actor],
    });
    expect(invalidateSpy).toHaveBeenCalledWith({
      queryKey: ["support-context", state.actor],
    });
    expect(invalidateSpy).toHaveBeenCalledWith({
      queryKey: ["notifications", state.actor],
    });
  });

  it("handles 409 conflict by keeping the reason and requiring reload and review before retry", async () => {
    activeContext = { ...context, can_manage: true };
    activeTicket = { ...ticket, mine: false, can_manage: true, version: 1 };
    const original = state.rpc.getMockImplementation()!;
    let attempts = 0;
    state.rpc.mockImplementation((name, params) => {
      if (name === "update_support_ticket" && ++attempts === 1) {
        activeTicket = { ...activeTicket, version: 2 };
        return response(null, { code: "PT409" });
      }
      return original(name, params);
    });
    mount(`/admin/platform/support/${id}`);
    const user = userEvent.setup();
    await user.click(
      await screen.findByRole("button", { name: "Ticket endgültig löschen" }),
    );
    const dialog = within(screen.getByRole("dialog"));
    const reason = dialog.getByLabelText(/Begründung/);
    await user.type(reason, "Confirmed spam request");
    await user.click(dialog.getByRole("button", { name: "Endgültig löschen" }));
    expect(
      await dialog.findByText(/Dieses Ticket wurde geändert/),
    ).toBeVisible();
    expect(reason).toHaveValue("Confirmed spam request");
    expect(
      dialog.getByRole("button", { name: "Endgültig löschen" }),
    ).toBeDisabled();

    await user.click(
      dialog.getByRole("button", { name: "Bestätigten Stand neu laden" }),
    );
    await user.click(
      await dialog.findByRole("button", { name: "Aktuellen Stand geprüft" }),
    );
    await user.click(dialog.getByRole("button", { name: "Endgültig löschen" }));
    await waitFor(() =>
      expect(state.rpc).toHaveBeenCalledWith("update_support_ticket", {
        p_ticket_id: id,
        p_action: "delete",
        p_payload: { reason: "Confirmed spam request" },
        p_expected_version: 2,
        p_request_id: expect.stringMatching(/^[0-9a-f-]{36}$/i),
      }),
    );
    expect(
      await screen.findByRole("heading", { name: "Supporttickets" }),
    ).toBeVisible();
  });
});
