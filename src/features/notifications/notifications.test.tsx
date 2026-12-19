/**
 * Regressions for safe inbox destinations, confirmed read state and retained drafts after
 * version conflicts. UI/SDK fixtures do not replace native notification authorization.
 */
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
import { MemoryRouter } from "react-router-dom";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import { NotificationsPage, SettingsPage } from "./notifications";
import { NotificationRow } from "./notification-common";
import { defaultDashboardPreferences } from "../dashboard/personal-api";
import { NotificationsMenu } from "./notifications-menu";
import {
  mergeNotificationPages,
  notificationKeys,
  notificationInboxQuery,
  notificationPreviewQuery,
} from "./api";

import {
  deliveryCategories,
  notificationChannelPreferencesPayloadSchema,
  type NotificationChannelPreferences,
} from "./channel-preferences-schema";

/** Represent the unchanged defaults of a current actor with no saved delivery overrides. */
function defaultChannels() {
  return notificationChannelPreferencesPayloadSchema.parse({
    email: Object.fromEntries(
      deliveryCategories.map((category) => [category, true]),
    ),
    push: Object.fromEntries(
      deliveryCategories
        .filter((category) => category !== "company_orders")
        .map((category) => [category, true]),
    ),
  });
}

const state = vi.hoisted(() => ({
  rpc: vi.fn(),
  actor: "actor-a",
  online: true,
  roles: ["lecturer"] as string[],
  rejectMark: false,
  staleSave: false,
  channels: undefined as NotificationChannelPreferences | undefined,
  attention: {
    enabled: false,
    start_time: "22:00",
    end_time: "07:00",
    time_zone: "UTC",
    version: 0,
  },
}));
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc: state.rpc }) }));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: state.actor } } }),
}));
vi.mock("../../lib/queries", () => ({
  userRolesQuery: (actor: string) => ({
    queryKey: ["user-roles", actor],
    queryFn: async () => state.roles,
  }),
  permissionsQuery: (actor: string) => ({
    queryKey: ["permissions", actor],
    queryFn: async () => [],
  }),
  profileQuery: (actor: string) => ({
    queryKey: ["profile", actor],
    queryFn: async () => ({ time_zone: "UTC" }),
  }),
}));
vi.mock("../../lib/online", () => ({
  useOnline: () => state.online,
  requireOnline: () => {
    if (!state.online) throw new Error("offline");
  },
}));
const clients: QueryClient[] = [];
const notice = {
  id: "fe82d6cc-91ef-4a98-8a59-c8c90ad7eaa4",
  kind: "claim_confirmed",
  title: "Fictional course <script>text</script>",
  href: "/jobs/job-a",
  read_at: null,
  created_at: "2026-11-15T10:00:00Z",
};
const initialPreferences = {
  chat: true,
  forum: true,
  job_updates: true,
  reminders: true,
  version: 1,
};
beforeEach(async () => {
  vi.stubGlobal("matchMedia", () => ({
    matches: false,
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
  }));
  state.actor = "actor-a";
  state.roles = ["lecturer"];
  state.online = true;
  state.rejectMark = false;
  state.staleSave = false;
  state.channels = { channels: defaultChannels(), version: 0 };
  state.attention = {
    enabled: false,
    start_time: "22:00",
    end_time: "07:00",
    time_zone: "UTC",
    version: 0,
  };
  await i18n.changeLanguage("de");
  state.rpc.mockImplementation(
    (name: string, payload?: Record<string, unknown>) => {
      let result: { data: unknown; error: unknown } = {
        data: null,
        error: null,
      };
      if (name === "notification_inbox")
        result.data = {
          items: payload?.p_unread_only ? [] : [notice],
          unread_count: 45,
          as_of: "2026-11-15T11:00:00Z",
        };
      else if (name === "notification_preferences")
        result.data = { ...initialPreferences };
      else if (name === "dashboard_preferences")
        result.data = defaultDashboardPreferences;
      else if (name === "notification_channel_preferences")
        result.data = state.channels;
      else if (name === "save_notification_channel_preferences") {
        const current = state.channels;
        if (!current || payload?.p_expected_version !== current.version)
          result = { data: null, error: { code: "PT409" } };
        else {
          state.channels = {
            channels: notificationChannelPreferencesPayloadSchema.parse(
              payload?.p_payload,
            ),
            version: current.version + 1,
          };
          result.data = state.channels;
        }
      } else if (name === "attention_preferences")
        result.data = { ...state.attention };
      else if (name === "save_attention_preferences") {
        if (payload?.p_expected_version !== state.attention.version)
          result = { data: null, error: { code: "PT409", message: "stale" } };
        else {
          state.attention = {
            ...(payload?.p_payload as Omit<typeof state.attention, "version">),
            version: state.attention.version + 1,
          };
          result.data = { ...state.attention };
        }
      } else if (name === "save_notification_preferences")
        result = state.staleSave
          ? { data: null, error: { code: "PT409", message: "stale" } }
          : {
              data: { ...(payload?.p_payload as object), version: 2 },
              error: null,
            };
      else if (name === "mark_notifications")
        result = state.rejectMark
          ? { data: null, error: { code: "42501", message: "denied" } }
          : { data: 1, error: null };
      else if (name === "refresh_my_notifications") result.data = 0;
      const request = Promise.resolve(result);
      return Object.assign(request, { abortSignal: () => request });
    },
  );
});
afterEach(() => {
  cleanup();
  clients.splice(0).forEach((client) => client.clear());
  vi.clearAllMocks();
});

/** Render the subject with the local providers required by this test. */
function view(component: React.ReactNode, initialEntries = ["/"]) {
  const client = new QueryClient({
    defaultOptions: {
      queries: { retry: false, gcTime: 0 },
      mutations: { retry: false },
    },
  });
  clients.push(client);
  client.setQueryData(["user-roles", state.actor], state.roles);
  return render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={initialEntries}>{component}</MemoryRouter>
    </QueryClientProvider>,
  );
}

it("keeps confirmed inbox rows visible after a temporary continuation failure and retries the same cursor", async () => {
  const normal = state.rpc.getMockImplementation()!;
  const page = Array.from({ length: 40 }, (_, index) => ({
    ...notice,
    id: `fe82d6cc-91ef-4a98-8a59-${String(index).padStart(12, "0")}`,
    title: `Inbox row ${index}`,
  }));
  let fail = true;
  state.rpc.mockImplementation((name, args) => {
    if (name !== "notification_inbox") return normal(name, args);
    if (args?.p_before_id && fail) {
      fail = false;
      return {
        abortSignal: async () => ({
          status: 503,
          data: null,
          error: { code: "" },
        }),
      };
    }
    return {
      abortSignal: async () => ({
        status: 200,
        error: null,
        data: {
          items: args?.p_before_id
            ? [{ ...notice, title: "Older scoped notification" }]
            : page,
          unread_count: 41,
          as_of: "2026-11-15T11:00:00Z",
        },
      }),
    };
  });
  view(<NotificationsPage />);
  const user = userEvent.setup();
  const row = await screen.findByText("Inbox row 0");
  await user.click(
    screen.getByRole("button", { name: "Weitere Meldungen laden" }),
  );
  const retry = await screen.findByRole("button", {
    name: "Weitere Ergebnisse erneut laden",
  });
  expect(row).toBeVisible();
  await user.click(retry);
  await screen.findByText("Older scoped notification");
  expect(row).toBeVisible();
  const inboxCalls = state.rpc.mock.calls.filter(
    ([name]) => name === "notification_inbox",
  );
  expect(inboxCalls.map(([, args]) => args.p_before_id)).toEqual([
    null,
    page[39].id,
    page[39].id,
  ]);
});

describe("connected notification inbox", () => {
  it.each([
    [],
    { items: [], unread_count: -1, as_of: "2026-11-15T11:00:00Z" },
    {
      items: [],
      unread_count: 20,
      quiet_active: true,
      as_of: "2026-11-15T11:00:00Z",
    },
    {
      items: [],
      unread_count: 20,
      quiet_active: false,
      attention_count: 3,
      as_of: "2026-11-15T11:00:00Z",
    },
    {
      items: [],
      unread_count: 20,
      quiet_active: true,
      attention_count: 21,
      as_of: "2026-11-15T11:00:00Z",
    },
    {
      items: [{ ...notice, href: "//foreign.example.invalid" }],
      unread_count: 1,
      as_of: "2026-11-15T11:00:00Z",
    },
    {
      items: [{ ...notice, href: "javascript:alert(1)" }],
      unread_count: 1,
      as_of: "2026-11-15T11:00:00Z",
    },
    {
      items: [{ ...notice, href: "/\\foreign.example.invalid" }],
      unread_count: 1,
      as_of: "2026-11-15T11:00:00Z",
    },
  ])(
    "rejects malformed or unsafe API data instead of rendering it: %j",
    async (data) => {
      const request = Promise.resolve({ data, error: null });
      state.rpc.mockReturnValueOnce(
        Object.assign(request, { abortSignal: () => request }),
      );
      const client = new QueryClient({
        defaultOptions: { queries: { retry: false } },
      });
      clients.push(client);
      await expect(
        client.fetchQuery(notificationPreviewQuery("actor-a")),
      ).rejects.toThrow();
    },
  );
  it("renders current safe links as text and uses the global unread count beyond the page", async () => {
    view(<NotificationsPage />);
    expect(await screen.findByText("45 ungelesen")).toBeVisible();
    expect(screen.getByText(notice.title)).toBeVisible();
    expect(screen.getByRole("link", { name: "Öffnen" })).toHaveAttribute(
      "href",
      "/jobs/job-a",
    );
    expect(document.querySelector("script")).toBeNull();
    await userEvent.click(
      screen.getByRole("button", {
        name: "Gesamten Posteingang als gelesen markieren",
      }),
    );
    await waitFor(() =>
      expect(state.rpc).toHaveBeenCalledWith("mark_notifications", {
        p_ids: null,
        p_all_before: "2026-11-15T11:00:00Z",
        p_read: true,
      }),
    );
  });
  it("a failed server acknowledgement keeps the notification unread and offers an honest error", async () => {
    state.rejectMark = true;
    view(<NotificationsPage />);
    await userEvent.click(
      await screen.findByRole("button", { name: "Als gelesen markieren" }),
    );
    expect(
      await screen.findByText(
        "Das hat nicht geklappt. Deine Änderung wurde nicht bestätigt.",
      ),
    ).toBeVisible();
    expect(
      screen.getByRole("button", { name: "Als gelesen markieren" }),
    ).toBeVisible();
    expect(state.rpc).toHaveBeenCalledWith("mark_notifications", {
      p_ids: [notice.id],
      p_all_before: null,
      p_read: true,
    });
  });
  it("duplicate menu observers share one actor-scoped metadata request", async () => {
    view(
      <>
        <NotificationsMenu id="actor-a" zone="UTC" />
        <NotificationsMenu id="actor-a" zone="UTC" />
      </>,
    );
    await waitFor(() => expect(screen.getAllByText("45")).toHaveLength(2));
    expect(
      state.rpc.mock.calls.filter(([name]) => name === "notification_inbox"),
    ).toHaveLength(1);
    expect(notificationPreviewQuery("actor-a").queryKey).not.toEqual(
      notificationPreviewQuery("actor-b").queryKey,
    );
    expect(
      notificationInboxQuery("actor-a", false).refetchInterval,
    ).toBeUndefined();
  });
  it("shows a direct inbox link and removes inapplicable controls in an empty preview", async () => {
    const client = new QueryClient();
    clients.push(client);
    client.setQueryData(notificationPreviewQuery("actor-a").queryKey, {
      items: [],
      unread_count: 0,
      as_of: "2026-11-15T11:00:00Z",
    });
    render(
      <MemoryRouter>
        <QueryClientProvider client={client}>
          <NotificationsMenu id="actor-a" zone="UTC" />
        </QueryClientProvider>
      </MemoryRouter>,
    );
    await userEvent.click(
      screen.getByLabelText("Benachrichtigungen: 0 ungelesen"),
    );
    expect(
      await screen.findByRole("link", { name: "Alle Benachrichtigungen" }),
    ).toHaveAttribute("href", "/notifications");
    expect(
      screen.getByText("Hier gibt es gerade keine Meldungen."),
    ).toBeVisible();
    expect(
      screen.queryByRole("combobox", { name: "Lesestatus" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", {
        name: "Gesamten Posteingang als gelesen markieren",
      }),
    ).not.toBeInTheDocument();
  });
  it("filters unread items without unmounting the filter and disables offline writes", async () => {
    state.online = false;
    view(<NotificationsPage />);
    await screen.findByText(notice.title);
    const filter = screen.getByRole("combobox");
    expect(
      screen.getByRole("button", { name: "Als gelesen markieren" }),
    ).toBeDisabled();
    await userEvent.selectOptions(filter, "unread");
    expect(
      await screen.findByText("Hier gibt es gerade keine Meldungen."),
    ).toBeVisible();
    expect(screen.getByRole("combobox")).toBe(filter);
    expect(
      state.rpc.mock.calls.filter(([name]) => name === "mark_notifications"),
    ).toHaveLength(0);
  });
});
it("opens the dashboard layout editor from the personal appearance settings", async () => {
  view(<SettingsPage />);
  const user = userEvent.setup();
  const appearance = (
    await screen.findByRole("heading", {
      name: "Darstellung & Sprache",
    })
  ).closest("section")!;
  const customize = within(appearance).getByRole("button", {
    name: "Dashboard anpassen",
  });
  await waitFor(() => expect(customize).toBeEnabled());
  await user.click(customize);
  expect(
    screen.getByRole("dialog", { name: "Dashboard anpassen" }),
  ).toBeVisible();
  await user.keyboard("{Escape}");
  expect(customize).toHaveFocus();
});

describe("notification delivery by category", () => {
  it("saves email and push changes independently and retains them across language changes", async () => {
    view(<SettingsPage />);
    const table = await screen.findByRole("table", {
      name: "Benachrichtigungen per E-Mail und Push",
    });
    const mailChat = within(table).getByRole("checkbox", {
      name: "E-Mail für Chatnachrichten",
    });
    const pushChat = within(table).getByRole("checkbox", {
      name: "Push für Chatnachrichten",
    });
    const pushInvoice = within(table).getByRole("checkbox", {
      name: "Push für Rechnungen und Zahlungen",
    });
    expect(mailChat).toBeChecked();
    expect(pushChat).toBeChecked();
    expect(within(table).getByText("Nicht verfügbar")).toBeInTheDocument();
    expect(
      within(table).queryByRole("checkbox", {
        name: "Push für Bestätigungen zu Unternehmensaufträgen",
      }),
    ).not.toBeInTheDocument();

    await userEvent.click(mailChat);
    await userEvent.click(pushInvoice);
    expect(pushChat).toBeChecked();
    await act(() => i18n.changeLanguage("en"));
    expect(
      within(table).getByRole("checkbox", { name: "Email for Chat messages" }),
    ).toBe(mailChat);
    expect(mailChat).not.toBeChecked();
    await userEvent.click(
      screen.getByRole("button", { name: "Save delivery choices" }),
    );
    expect(await screen.findByText("Delivery choices saved.")).toBeVisible();
    const defaults = defaultChannels();
    expect(state.rpc).toHaveBeenCalledWith(
      "save_notification_channel_preferences",
      {
        p_payload: {
          email: { ...defaults.email, chat: false },
          push: { ...defaults.push, invoices: false },
        },
        p_expected_version: 0,
      },
    );
    expect(state.rpc).not.toHaveBeenCalledWith(
      "save_notification_preferences",
      expect.anything(),
    );
    expect(state.rpc).not.toHaveBeenCalledWith(
      "save_delivery_preferences",
      expect.anything(),
    );
  });

  it("keeps the draft on a version conflict and reloads only after confirmation", async () => {
    view(<SettingsPage />);
    const email = await screen.findByRole("checkbox", {
      name: "E-Mail für Chatnachrichten",
    });
    await userEvent.click(email);
    const latest = defaultChannels();
    latest.push.chat = false;
    state.channels = { channels: latest, version: 2 };
    await userEvent.click(
      screen.getByRole("button", { name: "Versandarten speichern" }),
    );
    expect(
      await screen.findByText(/Die Versandarten wurden parallel geändert/),
    ).toBeVisible();
    expect(email).not.toBeChecked();
    expect(
      screen.getByRole("checkbox", { name: "Push für Chatnachrichten" }),
    ).toBeChecked();
    await userEvent.click(
      screen.getByRole("button", { name: "Aktuelle Versandarten laden" }),
    );
    await waitFor(() => expect(email).toBeChecked());
    expect(
      screen.getByRole("checkbox", { name: "Push für Chatnachrichten" }),
    ).not.toBeChecked();
  });

  it("leaves the existing preferences available on an older installation", async () => {
    const previous = state.rpc.getMockImplementation()!;
    state.rpc.mockImplementation((name, payload) =>
      name === "notification_channel_preferences"
        ? {
            abortSignal: async () => ({
              data: null,
              error: { code: "PGRST202" },
              status: 404,
            }),
          }
        : previous(name, payload),
    );
    view(<SettingsPage />);
    expect(
      await screen.findByRole("checkbox", { name: "Neue Chatnachrichten" }),
    ).toBeVisible();
    expect(
      screen.queryByRole("table", {
        name: "Benachrichtigungen per E-Mail und Push",
      }),
    ).not.toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });
});

describe("versioned notification preferences", () => {
  it("keeps the same draft and focus on a temporary reload error, then hides it on access denial", async () => {
    view(<SettingsPage />);
    const chat = await screen.findByRole("checkbox", {
      name: "Neue Chatnachrichten",
    });
    await userEvent.click(chat);
    const previous = state.rpc.getMockImplementation()!;
    let status = 503;
    state.rpc.mockImplementation((name, payload) =>
      name === "notification_preferences"
        ? {
            abortSignal: async () => ({
              data: null,
              error: { code: status === 403 ? "42501" : "" },
              status,
            }),
          }
        : previous(name, payload),
    );
    const reload = () =>
      clients.at(-1)!.refetchQueries({
        queryKey: notificationKeys.preferences(state.actor),
      });
    await act(reload);
    const section = screen
      .getByText("Benachrichtigungen", { selector: "summary" })
      .closest("details")!;
    expect(await within(section).findByRole("alert")).toBeVisible();
    expect(chat).toBeVisible();
    expect(chat).toHaveFocus();
    expect(chat).not.toBeChecked();
    status = 403;
    await act(reload);
    await waitFor(() => expect(chat).not.toBeInTheDocument());
    status = 503;
    await act(reload);
    expect(
      screen.queryByRole("checkbox", { name: "Neue Chatnachrichten" }),
    ).not.toBeInTheDocument();
    state.rpc.mockImplementation(previous);
    await act(reload);
    expect(
      await screen.findByRole("checkbox", { name: "Neue Chatnachrichten" }),
    ).toBeChecked();
  });

  it("loads delivery, attention and push preferences only after opening their section", async () => {
    view(<SettingsPage />);
    await screen.findByRole("checkbox", { name: "Neue Chatnachrichten" });
    const deliveryReads = () =>
      state.rpc.mock.calls.filter(([name]) =>
        [
          "attention_preferences",
          "delivery_preferences",
          "my_push_devices",
        ].includes(name),
      );
    expect(deliveryReads()).toHaveLength(0);
    const disclosure = screen.getByText("E-Mail, Push & Ruhezeiten");
    await userEvent.click(disclosure);
    await screen.findByRole("checkbox", {
      name: "Tägliche Ruhezeit aktivieren",
    });
    expect(deliveryReads().map(([name]) => name)).toEqual(
      expect.arrayContaining([
        "attention_preferences",
        "delivery_preferences",
        "my_push_devices",
      ]),
    );
  });

  it("keeps unsaved choices across language changes and saves only current-account fields", async () => {
    view(<SettingsPage />);
    const chat = await screen.findByRole("checkbox", {
      name: "Neue Chatnachrichten",
    });
    await userEvent.click(chat);
    await act(() => i18n.changeLanguage("en"));
    expect(screen.getByRole("checkbox", { name: "New chat messages" })).toBe(
      chat,
    );
    expect(chat).not.toBeChecked();
    await userEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findByText("Preferences saved.")).toBeVisible();
    expect(state.rpc).toHaveBeenCalledWith("save_notification_preferences", {
      p_payload: {
        chat: false,
        forum: true,
        job_updates: true,
        reminders: true,
      },
      p_expected_version: 1,
    });
  });
  it("saves the finance and calendar choices separately without changing the email channel", async () => {
    const previous = state.rpc.getMockImplementation()!;
    state.rpc.mockImplementation((name: string, payload) => {
      if (name !== "notification_preferences") return previous(name, payload);
      const request = Promise.resolve({
        data: { ...initialPreferences, events: true, invoices: false },
        error: null,
      });
      return Object.assign(request, { abortSignal: () => request });
    });

    view(<SettingsPage />);
    const events = await screen.findByRole("checkbox", {
      name: "Kalendereinladungen",
    });
    const invoices = screen.getByRole("checkbox", {
      name: "Rechnungen und Rechnungsprüfung",
    });
    expect(events).toBeChecked();
    expect(invoices).not.toBeChecked();
    await userEvent.click(events);
    await act(() => i18n.changeLanguage("en"));
    expect(screen.getByRole("checkbox", { name: "Calendar invitations" })).toBe(
      events,
    );
    expect(
      screen.getByRole("checkbox", { name: "Invoices and invoice review" }),
    ).toBe(invoices);
    await userEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findByText("Preferences saved.")).toBeVisible();
    expect(state.rpc).toHaveBeenCalledWith("save_notification_preferences", {
      p_payload: {
        chat: true,
        forum: true,
        job_updates: true,
        reminders: true,
        events: false,
        invoices: false,
      },
      p_expected_version: 1,
    });
    expect(
      state.rpc.mock.calls.some(
        ([name]) => name === "save_delivery_preferences",
      ),
    ).toBe(false);
  });

  it("stale writes preserve the draft until the user explicitly reloads", async () => {
    state.staleSave = true;
    view(<SettingsPage />);
    const chat = await screen.findByRole("checkbox", {
      name: "Neue Chatnachrichten",
    });
    await userEvent.click(chat);
    await userEvent.click(screen.getByRole("button", { name: "Speichern" }));
    expect(
      await screen.findByText(
        /Deine Einstellungen wurden zwischenzeitlich geändert/,
      ),
    ).toBeVisible();
    expect(chat).not.toBeChecked();
    await userEvent.click(
      screen.getByRole("button", { name: "Aktuellen Stand laden" }),
    );
    await waitFor(() => expect(chat).toBeChecked());
    expect(
      within(
        screen.getByRole("group", { name: "Benachrichtigungen" }),
      ).getAllByRole("checkbox"),
    ).toHaveLength(4);
  });
});

it("the newest fetched copy wins if notification cursor pages overlap", () => {
  const current = {
    ...notice,
    href: null,
    title: "",
    read_at: "2026-11-15T11:00:00Z",
  };
  const rows = mergeNotificationPages([
    { items: [current], unread_count: 0, as_of: current.read_at },
    { items: [notice], unread_count: 1, as_of: notice.created_at },
  ]);
  expect(rows).toEqual([current]);
});

it("filters out read preview rows and marks the whole inbox through its server cutoff", async () => {
  const originalRpc = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation((name, payload) =>
    name === "notification_inbox"
      ? {
          abortSignal: async () => ({
            data: {
              items: [
                notice,
                {
                  ...notice,
                  id: "5780cb31-643e-42be-a008-e17ec4946581",
                  title: "Already read",
                  read_at: notice.created_at,
                },
              ],
              unread_count: 45,
              as_of: "2026-11-15T11:00:00Z",
            },
            error: null,
          }),
        }
      : originalRpc(name, payload),
  );
  view(<NotificationsMenu id="actor-a" zone="UTC" />);
  await userEvent.click(
    await screen.findByLabelText("Benachrichtigungen: 45 ungelesen"),
  );
  expect(screen.getByText("Already read")).toBeVisible();
  await userEvent.selectOptions(
    screen.getByRole("combobox", { name: "Lesestatus" }),
    "unread",
  );
  expect(screen.queryByText("Already read")).toBeNull();
  expect(screen.getByText(notice.title)).toBeVisible();
  await userEvent.click(
    screen.getByRole("button", {
      name: "Gesamten Posteingang als gelesen markieren",
    }),
  );
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith("mark_notifications", {
      p_ids: null,
      p_all_before: "2026-11-15T11:00:00Z",
      p_read: true,
    }),
  );
});

it("keeps the published course code, title and job link in the course preview", async () => {
  const offer = {
    ...notice,
    kind: "course_offer_published",
    title: "S7011 – Software-Architektur und verteilte Systeme",
  };
  state.rpc.mockImplementationOnce(() => ({
    abortSignal: async () => ({
      data: { items: [offer], unread_count: 1, as_of: offer.created_at },
      error: null,
    }),
  }));
  view(<NotificationsMenu id="actor-a" zone="UTC" />);
  await userEvent.click(
    await screen.findByLabelText("Benachrichtigungen: 1 ungelesen"),
  );
  const preview = within(
    screen.getByRole("region", { name: "Benachrichtigungen" }),
  );
  const categories = within(
    preview.getByRole("group", { name: "Meldungen nach Bereich filtern" }),
  );
  expect(
    categories.getAllByRole("button").map((button) => button.textContent),
  ).toEqual([
    "Alle 1",
    "Nachrichten",
    "Kurse 1",
    "Aufgaben",
    "Finanzen",
    "Support",
  ]);
  await userEvent.click(categories.getByRole("button", { name: /^Kurse/ }));
  const row = within(preview.getByRole("listitem"));
  expect(row.getByText("Neuer Kursauftrag veröffentlicht")).toBeVisible();
  expect(row.getByText(offer.title)).toBeVisible();
  expect(row.getByRole("link", { name: "Öffnen" })).toHaveAttribute(
    "href",
    offer.href,
  );
});

it("shows a readable chat preview with its time and separate read action", async () => {
  const chat = {
    ...notice,
    id: "5780cb31-643e-42be-a008-e17ec4946581",
    kind: "chat_message",
    title:
      "Organisation der nächsten Durchführung\nDie Unterlagen sind fertig.",
    href: "/chat?conversation=course-chat",
  };
  const originalRpc = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation((name, payload) =>
    name === "notification_inbox"
      ? {
          abortSignal: async () => ({
            data: {
              items: [notice, chat],
              unread_count: 2,
              as_of: "2026-11-15T11:00:00Z",
            },
            error: null,
          }),
        }
      : originalRpc(name, payload),
  );
  view(<NotificationsMenu id="actor-a" zone="UTC" />);
  await userEvent.click(
    await screen.findByLabelText("Benachrichtigungen: 2 ungelesen"),
  );
  const panel = screen.getByRole("region", { name: "Benachrichtigungen" });
  const messages = within(panel).getByRole("button", { name: /^Nachrichten/ });
  await userEvent.click(messages);
  expect(messages).toHaveAttribute("aria-pressed", "true");
  expect(within(panel).queryByText(notice.title)).not.toBeInTheDocument();
  const row = within(panel).getByRole("listitem");
  expect(within(row).getByText("Neue Chatnachricht")).toBeVisible();
  expect(
    within(row).getByText(/Organisation der nächsten Durchführung/).textContent,
  ).toBe(chat.title);
  expect(row.querySelector("time")).toHaveAttribute(
    "datetime",
    chat.created_at,
  );
  expect(within(row).getByRole("link", { name: "Öffnen" })).toHaveAttribute(
    "href",
    chat.href,
  );
  await userEvent.click(
    within(row).getByRole("button", { name: "Als gelesen markieren" }),
  );
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith("mark_notifications", {
      p_ids: [chat.id],
      p_all_before: null,
      p_read: true,
    }),
  );
});

it("opening the inbox closes the native notification popover", async () => {
  view(<NotificationsMenu id="actor-a" zone="UTC" />);
  const summary = await screen.findByLabelText(
    "Benachrichtigungen: 45 ungelesen",
  );
  expect(summary).toHaveAccessibleName("Benachrichtigungen: 45 ungelesen");
  expect(screen.queryByText(notice.title)).not.toBeInTheDocument();
  await userEvent.click(summary);
  const menu = summary.closest("details")!;
  expect(menu).toHaveAttribute("open");
  await userEvent.click(
    await screen.findByRole("link", { name: "Alle Benachrichtigungen" }),
  );
  await waitFor(() => expect(menu).not.toHaveAttribute("open"));
  await waitFor(() =>
    expect(screen.queryByText(notice.title)).not.toBeInTheDocument(),
  );
});

it("keeps the complete unread count accessible when the badge reaches its visual limit", async () => {
  const originalRpc = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation((name, payload) =>
    name === "notification_inbox"
      ? {
          abortSignal: async () => ({
            data: {
              items: [notice],
              unread_count: 123,
              as_of: notice.created_at,
            },
            error: null,
          }),
        }
      : originalRpc(name, payload),
  );
  view(<NotificationsMenu id="actor-a" zone="UTC" />);
  const bell = await screen.findByLabelText(
    "Benachrichtigungen: 123 ungelesen",
  );
  expect(bell).toHaveAccessibleName("Benachrichtigungen: 123 ungelesen");
  expect(within(bell).getByText("99+")).toHaveAttribute("aria-hidden", "true");
});

it("lets keyboard users close the notification popover and returns focus to the bell", async () => {
  view(<NotificationsMenu id="actor-a" zone="UTC" />);
  const bell = await screen.findByLabelText("Benachrichtigungen: 45 ungelesen");
  await userEvent.click(bell);
  const inbox = await screen.findByRole("link", {
    name: "Alle Benachrichtigungen",
  });
  inbox.focus();
  await userEvent.keyboard("{Escape}");
  expect(bell.closest("details")).not.toHaveAttribute("open");
  expect(bell).toHaveFocus();
});

it("closes on a tap outside and leaves the tapped control usable", async () => {
  await i18n.changeLanguage("en");
  const selected = vi.fn();
  view(
    <>
      <NotificationsMenu id="actor-a" zone="UTC" />
      <button onClick={selected}>Other action</button>
    </>,
  );
  const bell = await screen.findByLabelText("Notifications: 45 unread");
  await userEvent.click(bell);
  expect(bell.closest("details")).toHaveAttribute("open");
  const outside = screen.getByRole("button", { name: "Other action" });
  await userEvent.click(outside);
  expect(bell.closest("details")).not.toHaveAttribute("open");
  expect(outside).toHaveFocus();
  expect(selected).toHaveBeenCalledOnce();
});

describe("effective quiet-hour settings", () => {
  it("replaces a pending first bell request after saving quiet hours", async () => {
    await i18n.changeLanguage("en");
    state.attention.enabled = true;
    type InboxReply = { data: Record<string, unknown>; error: null };
    let resolveStale!: (reply: InboxReply) => void;
    const stale = new Promise<InboxReply>((resolve) => {
      resolveStale = resolve;
    });
    const originalRpc = state.rpc.getMockImplementation()!;
    const inbox = {
      items: [notice],
      unread_count: 20,
      as_of: "2026-11-15T11:00:00Z",
    };
    let requests = 0;
    state.rpc.mockImplementation((name, payload) => {
      if (name !== "notification_inbox") return originalRpc(name, payload);
      requests += 1;
      return {
        abortSignal: () =>
          requests === 1
            ? stale
            : Promise.resolve({
                data: { ...inbox, quiet_active: false },
                error: null,
              }),
      };
    });
    view(
      <>
        <NotificationsMenu id="actor-a" zone="UTC" />
        <SettingsPage />
      </>,
    );
    await userEvent.click(screen.getByText("Email, push & quiet hours"));
    const enabled = await screen.findByRole("checkbox", {
      name: "Enable daily quiet hours",
    });
    expect(enabled).toBeChecked();
    expect(requests).toBe(1);
    await userEvent.click(enabled);
    await userEvent.click(
      screen.getByRole("button", { name: "Save quiet hours" }),
    );
    await expect(
      screen.findByLabelText("Notifications: 20 unread"),
    ).resolves.toBeVisible();
    await act(async () => {
      resolveStale({
        data: { ...inbox, quiet_active: true, attention_count: 3 },
        error: null,
      });
    });
    expect(screen.getByLabelText("Notifications: 20 unread")).toBeVisible();
    expect(requests).toBe(2);
  });
  it("retains an unsaved time/checkbox across language changes and saves its independent version", async () => {
    view(<SettingsPage />);
    await userEvent.click(screen.getByText("E-Mail, Push & Ruhezeiten"));
    const enabled = await screen.findByRole("checkbox", {
      name: "Tägliche Ruhezeit aktivieren",
    });
    const start = screen.getByLabelText("Beginn der Ruhezeit");
    await userEvent.click(enabled);
    fireEvent.change(start, { target: { value: "21:30" } });
    await act(() => i18n.changeLanguage("en"));
    expect(screen.getByLabelText("Quiet hours start")).toBe(start);
    expect(start).toHaveValue("21:30");
    expect(
      screen.getByRole("checkbox", { name: "Enable daily quiet hours" }),
    ).toBeChecked();
    await userEvent.click(
      screen.getByRole("button", { name: "Save quiet hours" }),
    );
    expect(await screen.findByText("Quiet hours saved.")).toBeVisible();
    expect(state.rpc).toHaveBeenCalledWith("save_attention_preferences", {
      p_payload: {
        enabled: true,
        start_time: "21:30",
        end_time: "07:00",
        time_zone: "UTC",
      },
      p_expected_version: 0,
    });
    expect(
      state.rpc.mock.calls.filter(
        ([name]) => name === "save_notification_preferences",
      ),
    ).toHaveLength(0);
  });
  it("a stale server version keeps the quiet draft until explicit reload", async () => {
    view(<SettingsPage />);
    await userEvent.click(screen.getByText("E-Mail, Push & Ruhezeiten"));
    const enabled = await screen.findByRole("checkbox", {
      name: "Tägliche Ruhezeit aktivieren",
    });
    await userEvent.click(enabled);
    state.attention = {
      enabled: false,
      start_time: "23:00",
      end_time: "06:00",
      time_zone: "America/Buenos_Aires",
      version: 2,
    };
    await userEvent.click(
      screen.getByRole("button", { name: "Ruhezeiten speichern" }),
    );
    expect(
      await screen.findByText(
        /Die Ruhezeiten wurden zwischenzeitlich geändert/,
      ),
    ).toBeVisible();
    expect(enabled).toBeChecked();
    await userEvent.click(
      screen.getByRole("button", { name: "Aktuelle Ruhezeiten laden" }),
    );
    await waitFor(() => expect(enabled).not.toBeChecked());
    expect(screen.getByLabelText("Beginn der Ruhezeit")).toHaveValue("23:00");
    expect(screen.getByLabelText("Zeitzone der Ruhezeit")).toHaveValue(
      "America/Buenos_Aires",
    );
  });
  it("offline edits remain a local draft and cannot issue a preference mutation", async () => {
    state.online = false;
    view(<SettingsPage />);
    await userEvent.click(screen.getByText("E-Mail, Push & Ruhezeiten"));
    await userEvent.click(
      await screen.findByRole("checkbox", {
        name: "Tägliche Ruhezeit aktivieren",
      }),
    );
    const save = screen.getByRole("button", { name: "Ruhezeiten speichern" });
    expect(save).toBeDisabled();
    await userEvent.click(save);
    expect(
      state.rpc.mock.calls.filter(
        ([name]) => name === "save_attention_preferences",
      ),
    ).toHaveLength(0);
  });
  it("offers valid time zones and preserves an existing alias until the user chooses another zone", async () => {
    state.attention.time_zone = "US/Eastern";
    view(<SettingsPage />);
    await userEvent.click(screen.getByText("E-Mail, Push & Ruhezeiten"));
    const zone = await screen.findByRole("combobox", {
      name: "Zeitzone der Ruhezeit",
    });
    expect(zone).toHaveValue("US/Eastern");
    const common = within(zone).getByRole("group", {
      name: "Häufige Zeitzonen",
    });
    const adelaide = within(common).getByRole("option", {
      name: "Australia/Adelaide",
    });
    await userEvent.selectOptions(zone, adelaide);
    await userEvent.click(
      screen.getByRole("button", { name: "Ruhezeiten speichern" }),
    );
    await waitFor(() =>
      expect(state.rpc).toHaveBeenCalledWith("save_attention_preferences", {
        p_payload: expect.objectContaining({ time_zone: "Australia/Adelaide" }),
        p_expected_version: 0,
      }),
    );
  });

  it("the quiet bell preserves the full inbox counter and exposes only critical attention without acknowledging anything", async () => {
    const request = Promise.resolve({
      data: {
        items: [],
        unread_count: 20,
        quiet_active: true,
        attention_count: 3,
        as_of: "2026-11-15T11:00:00Z",
      },
      error: null,
    });
    state.rpc.mockReturnValueOnce(
      Object.assign(request, { abortSignal: () => request }),
    );
    view(<NotificationsMenu id="actor-a" zone="UTC" />);
    expect(await screen.findByText("3")).toBeVisible();
    expect(
      screen.getByLabelText(
        "Benachrichtigungen: 3 wichtige ungelesene Meldungen; Ruhezeit aktiv; 20 insgesamt ungelesen",
      ),
    ).toBeVisible();
    expect(
      clients
        .at(-1)!
        .getQueryData(notificationPreviewQuery("actor-a").queryKey),
    ).toMatchObject({ unread_count: 20, attention_count: 3 });
    expect(
      state.rpc.mock.calls.filter(([name]) => name === "mark_notifications"),
    ).toHaveLength(0);
  });
});

it("guest settings load only appearance and own-profile links without notification RPCs", async () => {
  state.roles = ["guest"];
  view(<SettingsPage />);
  expect(
    await screen.findByRole("link", { name: "Profil bearbeiten" }),
  ).toBeVisible();
  expect(
    screen.queryByText("E-Mail, Push & Ruhezeiten"),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByText("Benachrichtigungen einstellen"),
  ).not.toBeInTheDocument();
  expect(
    state.rpc.mock.calls.some(([name]) =>
      [
        "notification_preferences",
        "notification_channel_preferences",
        "attention_preferences",
        "notification_delivery_preferences",
      ].includes(name),
    ),
  ).toBe(false);
});
it("filters only loaded preview categories and retains invoice and message rows under All", async () => {
  const invoice = {
    ...notice,
    id: "65e9754a-5475-41fc-85d7-f33a263f08a2",
    kind: "invoice_paid",
    title: "Fictional paid invoice",
    href: "/finance",
  };
  state.rpc.mockImplementation((name: string) => {
    const request = Promise.resolve({
      data:
        name === "notification_inbox"
          ? {
              items: [notice, invoice],
              unread_count: 45,
              as_of: "2026-11-15T11:00:00Z",
            }
          : null,
      error: null,
    });
    return Object.assign(request, { abortSignal: () => request });
  });
  view(<NotificationsMenu id="actor-a" zone="UTC" />);
  fireEvent.click(document.querySelector(".notification-menu>summary")!);
  await screen.findByText(invoice.title);
  await userEvent.click(screen.getByRole("button", { name: /^Finanzen/ }));
  expect(screen.getByText(invoice.title)).toBeVisible();
  expect(screen.queryByText(notice.title)).not.toBeInTheDocument();
  expect(
    screen.getByText(
      "Filtert die zuletzt geladenen Meldungen dieser Vorschau.",
    ),
  ).toBeVisible();
  await userEvent.click(screen.getByRole("button", { name: /^Alle/ }));
  expect(screen.getByText(notice.title)).toBeVisible();
  expect(screen.getByText(invoice.title)).toBeVisible();
});
it("shows a participant's course inbox without offering operational preferences or reminder refresh", async () => {
  state.roles = ["participant"];
  const courseNotice = {
    ...notice,
    kind: "course_resource_shared",
    title: "Fictional learning material",
    href: "/courses/course-a/workspace",
  };
  state.rpc.mockImplementation((name: string) => {
    if (name !== "notification_inbox")
      throw new Error("unexpected participant RPC");
    const request = Promise.resolve({
      data: {
        items: [courseNotice],
        unread_count: 1,
        as_of: "2026-11-15T11:00:00Z",
      },
      error: null,
    });
    return Object.assign(request, { abortSignal: () => request });
  });
  view(<NotificationsPage />);
  expect(await screen.findByText("Fictional learning material")).toBeVisible();
  expect(screen.getByRole("link", { name: "Öffnen" })).toHaveAttribute(
    "href",
    "/courses/course-a/workspace",
  );
  expect(
    screen.queryByRole("link", { name: /Einstellungen|Preferences/ }),
  ).toBeNull();
  expect(state.rpc.mock.calls.map(([name]) => name)).toEqual([
    "notification_inbox",
  ]);
});

it("hides every loaded participant notification when a window refresh is denied", async () => {
  state.roles = ["participant"];
  const rows = Array.from({ length: 41 }, (_, index) => ({
    ...notice,
    id: `fe82d6cc-91ef-4a98-8a59-${String(41 - index).padStart(12, "0")}`,
    kind: "course_resource_shared",
    title:
      index === 40
        ? "Older restricted material"
        : `Fictional material ${index}`,
    href: "/courses/course-a/workspace",
  }));
  let allowed = true;
  state.rpc.mockImplementation(
    (name: string, args: Record<string, unknown>) => {
      if (name !== "notification_inbox")
        throw new Error("unexpected participant RPC");
      return {
        abortSignal: async () =>
          allowed
            ? {
                data: {
                  items: args.p_window_pages
                    ? rows
                    : args.p_before_id
                      ? rows.slice(40)
                      : rows.slice(0, 40),
                  unread_count: 41,
                  as_of: "2026-11-15T11:00:00Z",
                  quiet_active: false,
                },
                error: null,
                status: 200,
              }
            : { data: null, error: { code: "42501" }, status: 403 },
      };
    },
  );
  view(<NotificationsPage />);
  fireEvent.click(
    await screen.findByRole("button", { name: "Weitere Meldungen laden" }),
  );
  expect(await screen.findByText("Older restricted material")).toBeVisible();
  state.rpc.mockClear();

  allowed = false;
  await act(async () => {
    await clients.at(-1)!.refetchQueries({
      queryKey: notificationInboxQuery(state.actor, false).queryKey,
    });
  });
  expect(state.rpc).toHaveBeenCalledExactlyOnceWith("notification_inbox", {
    p_unread_only: false,
    p_before_at: null,
    p_before_id: null,
    p_window_pages: 2,
  });
  expect(await screen.findByRole("alert")).toBeVisible();
  expect(
    screen.queryByText("Older restricted material"),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("link", { name: "Öffnen" }),
  ).not.toBeInTheDocument();
});

it.each([
  [
    "de",
    [
      "Überzahlungskorrektur zur Bestätigung vorgelegt",
      "Überzahlungskorrektur bestätigt",
      "Überzahlungskorrektur beanstandet",
      "Überzahlungskorrektur zurückgezogen",
      "Rückzahlung einer Überzahlung erfasst",
      "Rückzahlungseintrag zu einer Überzahlung berichtigt",
    ],
  ],
  [
    "en",
    [
      "Overpayment correction ready for confirmation",
      "Overpayment correction acknowledged",
      "Overpayment correction disputed",
      "Overpayment correction withdrawn",
      "Repayment of an overpayment recorded",
      "Overpayment repayment entry voided",
    ],
  ],
])(
  "displays all six %s correction notices and exact internal links without a resource title",
  async (language, labels) => {
    await i18n.changeLanguage(language);
    const opaqueId = notice.id;
    const cases = [
      ["proposed", "/finance#correction-" + opaqueId],
      ["acknowledged", "/finance?series=" + opaqueId],
      ["disputed", "/finance?series=" + opaqueId],
      ["withdrawn", "/finance#correction-" + opaqueId],
      ["repayment_recorded", "/finance#correction-" + opaqueId],
      ["repayment_voided", "/finance#correction-" + opaqueId],
    ];
    const items = cases.map(([action, href], index) => ({
      ...notice,
      id: opaqueId.slice(0, -1) + index,
      kind: "invoice_correction_" + action,
      title: "",
      href,
    }));
    state.rpc.mockImplementation((name: string) => {
      const request = Promise.resolve({
        data:
          name === "notification_inbox"
            ? {
                items,
                unread_count: items.length,
                as_of: "2026-11-15T11:00:00Z",
              }
            : null,
        error: null,
      });
      return Object.assign(request, { abortSignal: () => request });
    });
    view(<NotificationsPage />);
    for (const [index, label] of labels.entries()) {
      const row = (await screen.findByText(label)).closest("li")!;
      expect(within(row).getByRole("link")).toHaveAttribute(
        "href",
        cases[index][1],
      );
      expect(row.querySelector("p")).not.toBeInTheDocument();
    }
  },
);

it("shows an eligible staff invoice submission under finance with its server-resolved link", async () => {
  const previous = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation((name: string, payload) => {
    if (name !== "notification_inbox") return previous(name, payload);
    const request = Promise.resolve({
      data: {
        items: [
          {
            ...notice,
            kind: "invoice_received_for_review",
            title: "",
            href: "/finance",
          },
        ],
        unread_count: 1,
        as_of: "2026-11-15T11:00:00Z",
      },
      error: null,
    });
    return Object.assign(request, { abortSignal: () => request });
  });
  view(<NotificationsPage />);
  await userEvent.click(
    await screen.findByRole("button", { name: "Finanzen" }),
  );
  const row = (
    await screen.findByText("Neue Rechnung zur Prüfung eingereicht")
  ).closest("li")!;
  expect(within(row).getByRole("link")).toHaveAttribute("href", "/finance");
  expect(row.querySelector("p")).not.toBeInTheDocument();
});

it("dismisses the bell popover when opening an own correction on the current Finance page", async () => {
  state.rpc.mockImplementation((name: string) => {
    const request = Promise.resolve({
      data:
        name === "notification_inbox"
          ? {
              items: [
                {
                  ...notice,
                  kind: "invoice_correction_proposed",
                  href: "/finance#correction-" + notice.id,
                  title: "",
                },
              ],
              unread_count: 1,
              as_of: "2026-11-15T11:00:00Z",
            }
          : null,
      error: null,
    });
    return Object.assign(request, { abortSignal: () => request });
  });
  const { container } = view(<NotificationsMenu id="actor-a" zone="UTC" />, [
    "/finance",
  ]);
  const disclosure =
    container.querySelector<HTMLDetailsElement>(".notification-menu")!;
  fireEvent.click(disclosure.querySelector("summary")!);
  expect(disclosure.open).toBe(true);
  await userEvent.click(await screen.findByRole("link", { name: "Öffnen" }));
  expect(disclosure.open).toBe(false);
});

it("marks only displayed unread IDs while a category is selected", async () => {
  const chat = {
    ...notice,
    id: "9c05dfad-a359-49be-b391-7837bb03de53",
    kind: "chat_message",
    title: "Fictional message",
  };
  const original = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation((name, ...args) => {
    if (name !== "notification_inbox") return original(name, ...args);
    const response = Promise.resolve({
      data: {
        items: [notice, chat],
        unread_count: 2,
        as_of: "2026-11-15T11:00:00Z",
      },
      error: null,
    });
    return Object.assign(response, { abortSignal: () => response });
  });
  view(<NotificationsPage />);
  await screen.findByText(chat.title);
  await userEvent.click(screen.getByRole("button", { name: /^Nachrichten/ }));
  expect(screen.queryByText(notice.title)).not.toBeInTheDocument();
  await userEvent.click(
    screen.getByRole("button", {
      name: "Angezeigte Meldungen dieser Kategorie als gelesen markieren",
    }),
  );
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith("mark_notifications", {
      p_ids: [chat.id],
      p_all_before: null,
      p_read: true,
    }),
  );
});

it("disables the category action when only other categories have unread notifications", async () => {
  const chat = {
    ...notice,
    id: "9c05dfad-a359-49be-b391-7837bb03de53",
    kind: "chat_message",
    title: "Fictional read message",
    read_at: "2026-11-15T11:00:00Z",
  };
  const original = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation((name, ...args) => {
    if (name !== "notification_inbox") return original(name, ...args);
    const response = Promise.resolve({
      data: {
        items: [notice, chat],
        unread_count: 1,
        as_of: "2026-11-15T11:00:00Z",
      },
      error: null,
    });
    return Object.assign(response, { abortSignal: () => response });
  });
  view(<NotificationsPage />);
  await screen.findByText(chat.title);
  await userEvent.click(screen.getByRole("button", { name: /^Nachrichten$/ }));
  const markCategory = screen.getByRole("button", {
    name: "Angezeigte Meldungen dieser Kategorie als gelesen markieren",
  });
  expect(markCategory).toBeDisabled();
  await userEvent.click(markCategory);
  expect(
    state.rpc.mock.calls.some(([name]) => name === "mark_notifications"),
  ).toBe(false);
  expect(screen.getByText(chat.title)).toBeVisible();
});

it.each([
  ["de", "Kurse", "Neue Kursaufgabe verfügbar"],
  ["en", "Courses", "New course assignment available"],
])(
  "shows first assignment publication in the %s course category",
  async (language, category, label) => {
    await i18n.changeLanguage(language);
    state.roles = ["participant"];
    const href = "/courses/fictional-run/workspace#course-submissions";
    state.rpc.mockImplementation((name: string) => {
      const request = Promise.resolve({
        data:
          name === "notification_inbox"
            ? {
                items: [
                  {
                    ...notice,
                    kind: "course_assignment_published",
                    title: "Fictional practice exercise",
                    href,
                  },
                ],
                unread_count: 1,
                as_of: "2026-11-15T11:00:00Z",
              }
            : null,
        error: null,
      });
      return Object.assign(request, { abortSignal: () => request });
    });
    view(<NotificationsPage />);
    await userEvent.click(
      await screen.findByRole("button", { name: category }),
    );
    const row = (await screen.findByText(label)).closest("li")!;
    expect(within(row).getByText("Fictional practice exercise")).toBeVisible();
    expect(within(row).getByRole("link")).toHaveAttribute("href", href);
  },
);

describe("NotificationRow", () => {
  it("marks an unread row read once when clicking the row body or destination link", async () => {
    const mark = vi.fn();
    const user = userEvent.setup();
    view(
      <ul>
        <NotificationRow
          item={notice}
          zone="UTC"
          disabled={false}
          mark={mark}
        />
      </ul>,
    );
    await user.click(screen.getByText(notice.title));
    expect(mark).toHaveBeenCalledTimes(1);
    expect(mark).toHaveBeenCalledWith(notice.id, true);

    mark.mockClear();
    await user.click(screen.getByRole("link", { name: "Öffnen" }));
    expect(mark).toHaveBeenCalledTimes(1);
    expect(mark).toHaveBeenCalledWith(notice.id, true);
  });

  it("ignores clicks on nested interactive elements in an unread row body", async () => {
    const mark = vi.fn();
    const user = userEvent.setup();
    const { container } = view(
      <ul>
        <NotificationRow
          item={notice}
          zone="UTC"
          disabled={false}
          mark={mark}
        />
      </ul>,
    );
    await user.click(
      screen.getByRole("button", { name: "Als gelesen markieren" }),
    );
    expect(mark).toHaveBeenCalledTimes(1);
    expect(mark).toHaveBeenCalledWith(notice.id, true);

    mark.mockClear();
    const copy = container.querySelector(".notification-row-copy")!;
    const nestedInput = document.createElement("input");
    const nestedButton = document.createElement("button");
    nestedButton.type = "button";
    const nestedLink = document.createElement("a");
    nestedLink.href = "#nested";
    copy.append(nestedInput, nestedButton, nestedLink);

    await user.click(nestedInput);
    await user.click(nestedButton);
    await user.click(nestedLink);
    expect(mark).not.toHaveBeenCalled();
  });

  it.each([
    ["readOnly", { readOnly: true, disabled: false, read_at: null }],
    ["disabled", { readOnly: false, disabled: true, read_at: null }],
    [
      "already read",
      { readOnly: false, disabled: false, read_at: "2026-11-15T10:30:00Z" },
    ],
  ])(
    "does not mark when %s on row body or link click",
    async (_label, { readOnly, disabled, read_at }) => {
      const mark = vi.fn();
      const user = userEvent.setup();
      view(
        <ul>
          <NotificationRow
            item={{ ...notice, read_at }}
            zone="UTC"
            disabled={disabled}
            readOnly={readOnly}
            mark={mark}
          />
        </ul>,
      );
      await user.click(screen.getByText(notice.title));
      await user.click(screen.getByRole("link", { name: "Öffnen" }));
      expect(mark).not.toHaveBeenCalled();
    },
  );
});

describe("notifications UX enhancements", () => {
  it("requests p_unread_only=true in bell menu, exposes /settings link, and allows marking read items unread", async () => {
    const readRow = {
      ...notice,
      id: "aaaa1111-1111-4111-8111-111111111111",
      title: "Already read item",
      read_at: notice.created_at,
    };
    const unreadRow = {
      ...notice,
      id: "bbbb2222-2222-4222-8222-222222222222",
      title: "Older unread item",
      read_at: null,
    };
    const original = state.rpc.getMockImplementation()!;
    state.rpc.mockImplementation((name, payload) => {
      if (name === "notification_inbox") {
        const result = Promise.resolve({
          data: {
            items: payload?.p_unread_only ? [unreadRow] : [readRow],
            unread_count: 1,
            as_of: "2026-12-19T12:00:00Z",
          },
          error: null,
        });
        return Object.assign(result, { abortSignal: () => result });
      }
      return original(name, payload);
    });
    view(<NotificationsMenu id="actor-a" zone="UTC" />);
    const user = userEvent.setup();
    await user.click(
      await screen.findByLabelText("Benachrichtigungen: 1 ungelesen"),
    );
    expect(
      screen.getByRole("link", { name: "Benachrichtigungen einstellen" }),
    ).toHaveAttribute("href", "/settings");
    expect(
      screen.getByRole("button", { name: "Als ungelesen markieren" }),
    ).toBeVisible();
    await user.selectOptions(
      screen.getByRole("combobox", { name: "Lesestatus" }),
      "unread",
    );
    expect(await screen.findByText("Older unread item")).toBeVisible();
    expect(state.rpc).toHaveBeenCalledWith("notification_inbox", {
      p_limit: 8,
      p_unread_only: true,
    });
  });

  it("supports keyword search, date grouping, relative timestamps, quiet-hours notice, and inline undo", async () => {
    const now = Date.now();
    const todayIso = new Date(now - 5 * 60_000).toISOString();
    const yesterdayIso = new Date(now - 24 * 3_600_000).toISOString();
    const olderIso = new Date(now - 10 * 86_400_000).toISOString();
    const items = [
      {
        ...notice,
        id: "11111111-1111-4111-8111-111111111111",
        kind: "course_start_lecturer_reminder",
        title: "Alpha Seminar",
        created_at: todayIso,
      },
      {
        ...notice,
        id: "22222222-2222-4222-8222-222222222222",
        kind: "course_start_company_reminder",
        title: "Beta Workshop",
        created_at: yesterdayIso,
      },
      {
        ...notice,
        id: "33333333-3333-4333-8333-333333333333",
        kind: "support_update",
        title: "Gamma Ticket",
        created_at: olderIso,
      },
    ];
    const original = state.rpc.getMockImplementation()!;
    state.rpc.mockImplementation((name, payload) => {
      if (name === "notification_inbox") {
        const result = Promise.resolve({
          data: {
            items,
            unread_count: 3,
            quiet_active: true,
            attention_count: 1,
            as_of: new Date(now).toISOString(),
          },
          error: null,
        });
        return Object.assign(result, { abortSignal: () => result });
      }
      return original(name, payload);
    });
    view(<NotificationsPage />);
    expect(await screen.findByText("Alpha Seminar")).toBeVisible();
    expect(screen.getByText(/Ruhezeit aktiv/)).toBeVisible();
    expect(screen.getByText(/1 wichtiger ungelesener Hinweis/)).toBeVisible();
    expect(screen.getByRole("heading", { name: "Heute" })).toBeVisible();
    expect(screen.getByRole("heading", { name: "Gestern" })).toBeVisible();
    expect(screen.getByRole("heading", { name: "Älter" })).toBeVisible();
    expect(screen.getByText("vor 5 Min.")).toHaveAttribute("title");
    expect(
      screen.getByRole("button", { name: /Kurse\s*2/ }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: /Support\s*1/ }),
    ).toBeInTheDocument();
    expect(screen.getByText("Kursstart-Erinnerung (Lehrkraft)")).toBeVisible();
    expect(
      screen.getByText("Kursstart-Erinnerung (Unternehmen)"),
    ).toBeVisible();

    const user = userEvent.setup();
    const search = screen.getByRole("searchbox", {
      name: "Meldungen durchsuchen",
    });
    await user.type(search, "Beta");
    expect(screen.queryByText("Alpha Seminar")).not.toBeInTheDocument();
    expect(screen.getByText("Beta Workshop")).toBeVisible();
    await user.click(
      screen.getByRole("button", { name: "Suche zurücksetzen" }),
    );
    expect(screen.getByText("Alpha Seminar")).toBeVisible();

    await user.click(
      screen.getByRole("button", {
        name: "Gesamten Posteingang als gelesen markieren",
      }),
    );
    const undo = await screen.findByRole("button", { name: "Rückgängig" });
    await user.click(undo);
    await waitFor(() =>
      expect(state.rpc).toHaveBeenCalledWith("mark_notifications", {
        p_ids: [items[0].id, items[1].id, items[2].id],
        p_all_before: null,
        p_read: false,
      }),
    );
  });
});
