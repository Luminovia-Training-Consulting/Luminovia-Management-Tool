/**
 * Regressions for visibility-bound read receipts and retries after uncertain outcomes. SDK/DOM
 * fixtures do not replace native chat acceptance.
 */
import { afterEach, expect, it, vi } from "vitest";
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
import { ChatThread } from "./thread";
import * as dates from "../../lib/dates";
import type { ChatMessage, ChatRoom } from "./types";

const { rpc } = vi.hoisted(() => ({
  rpc: vi.fn().mockResolvedValue({ data: [], error: null }),
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    rpc: (name: string, args?: unknown) => {
      const request = rpc(name, ...(args === undefined ? [] : [args]));
      return Object.assign(request, { abortSignal: () => request });
    },
  }),
}));
vi.mock("./realtime", () => ({
  useChatRealtime: () => ({ status: "connected", revoked: false }),
}));
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
  vi.restoreAllMocks();
  rpc.mockResolvedValue({ data: [], error: null });
});
it("retains exactly one composer and its unsent draft across room-list refreshes", async () => {
  const user = userEvent.setup();
  const client = new QueryClient({
    defaultOptions: {
      queries: { retry: false, staleTime: Infinity },
      mutations: { retry: false },
    },
  });
  const room: ChatRoom = {
    id: "room",
    kind: "dm",
    title: "Other lecturer",
    job_id: null,
    owner_id: null,
    unread_count: 0,
    last_message_at: null,
    muted: false,
  };
  client.setQueryData(["profile", "actor"], { time_zone: "Europe/Berlin" });
  client.setQueryData(["chat-messages", "actor", "room", ""], {
    pages: [[]],
    pageParams: [null],
  });
  const element = (next: ChatRoom) => (
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <ChatThread
          actor="actor"
          room={next}
          canManageCourses={false}
          onBack={() => undefined}
        />
      </MemoryRouter>
    </QueryClientProvider>
  );
  const view = render(element(room));
  expect(
    screen.getAllByRole("button", { name: "Nachricht senden" }),
  ).toHaveLength(1);
  await user.type(
    screen.getByLabelText("Deine Nachricht"),
    "Ungesendeter Entwurf",
  );
  // Optional tools must not consume the initial transcript or remount an unsent draft.
  const tools = document.querySelector<HTMLElement>(".chat-thread-tools")!;
  expect(tools).not.toHaveAttribute("open");
  expect(
    within(view.container.querySelector("header")!).queryByRole("button", {
      name: "Löschfrist für diesen Chat",
    }),
  ).not.toBeInTheDocument();
  await user.click(
    screen.getByText("Suche, angeheftete Nachrichten & Hinweise"),
  );
  expect(tools).toHaveAttribute("open");
  expect(
    await within(tools).findByRole("button", {
      name: "Löschfrist für diesen Chat",
    }),
  ).toBeVisible();
  expect(screen.getByLabelText("Deine Nachricht")).toHaveValue(
    "Ungesendeter Entwurf",
  );
  await user.click(
    screen.getByText("Suche, angeheftete Nachrichten & Hinweise"),
  );
  expect(tools).not.toHaveAttribute("open");
  for (let count = 1; count <= 4; count++) {
    view.rerender(
      element({
        ...room,
        unread_count: count,
        title: `Other lecturer ${count}`,
      }),
    );
    expect(
      screen.getAllByRole("button", { name: "Nachricht senden" }),
    ).toHaveLength(1);
    expect(
      screen.getAllByRole("textbox", { name: "Deine Nachricht" }),
    ).toHaveLength(1);
    expect(screen.getByLabelText("Deine Nachricht")).toHaveValue(
      "Ungesendeter Entwurf",
    );
  }
});

const latestMessage: ChatMessage = {
  id: "latest",
  room_id: "room",
  sender_id: "peer",
  sender_name: "Fictional Peer",
  body: "Confirmed fictional message",
  created_at: "2026-01-01T08:00:00Z",
  edited_at: null,
  deleted_at: null,
  document_id: null,
  reactions: [],
};

/** Create an isolated real thread with fictional history and controlled read receipts. */
function populatedThread(messageId?: string, messageCount = 1) {
  HTMLElement.prototype.scrollIntoView = vi.fn();
  const client = new QueryClient({
    defaultOptions: {
      queries: { retry: false, staleTime: Infinity },
      mutations: { retry: false },
    },
  });
  client.setQueryData(["profile", "actor"], { time_zone: "Europe/Berlin" });
  client.setQueryData(["chat-messages", "actor", "room", ""], {
    pages: [
      Array.from({ length: messageCount }, (_, index) =>
        index === 0
          ? latestMessage
          : {
              ...latestMessage,
              id: `earlier-${index}`,
              body: `Fictional message ${index}`,
              created_at: new Date(
                Date.parse(latestMessage.created_at) - index * 60_000,
              ).toISOString(),
            },
      ),
    ],
    pageParams: [null],
  });
  const room: ChatRoom = {
    id: "room",
    kind: "dm",
    title: "Fictional Peer",
    job_id: null,
    owner_id: null,
    unread_count: 1,
    last_message_at: null,
    muted: false,
  };
  const element = () => (
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <ChatThread
          actor="actor"
          room={room}
          messageId={messageId}
          canManageCourses={false}
          onBack={() => undefined}
        />
      </MemoryRouter>
    </QueryClientProvider>
  );
  const view = render(element());
  return { client, view, element };
}

it("opens a linked older message with one scoped read and retracts it after access loss", async () => {
  const id = "32820261-547f-446e-8ef2-be6c361d94a6";
  const historical = {
    ...latestMessage,
    id,
    body: "Fictional older linked message",
    created_at: "2025-01-01T08:00:00Z",
  };
  let allowed = true;
  rpc.mockImplementation(async (name: string) => {
    if (name === "chat_history_context") {
      return allowed
        ? { data: [historical], error: null }
        : { data: null, error: { code: "42501" }, status: 403 };
    }
    return { data: [], error: null };
  });
  // Measure the linked read with a fresh transcript. Slow initial renders in
  // a parallel test run can otherwise cross the real one-second stale window.
  const mountingTime = vi.spyOn(Date, "now").mockReturnValue(Date.now());
  let thread: ReturnType<typeof populatedThread>;
  try {
    thread = populatedThread(id, 40);
  } finally {
    mountingTime.mockRestore();
  }
  const { client, view } = thread;
  const dialog = await screen.findByRole("dialog", {
    name: "Verlinkte Nachricht",
  });
  expect(await within(dialog).findByText(historical.body)).toBeVisible();
  expect(
    within(dialog).queryByRole("button", { name: "Auf Nachricht antworten" }),
  ).toBeNull();
  expect(rpc.mock.calls).toEqual([
    ["chat_history_context", { p_room_id: "room", p_message_id: id }],
  ]);

  allowed = false;
  await act(async () => {
    await client.invalidateQueries({
      queryKey: ["chat-messages", "actor", "room", "context", id],
    });
  });
  expect(await within(dialog).findByRole("alert")).toHaveTextContent(
    "Die verlinkte Nachricht ist nicht verfügbar.",
  );
  expect(within(dialog).queryByText(historical.body)).toBeNull();
  await userEvent.click(
    within(dialog).getByRole("button", { name: "Schließen" }),
  );
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.getByText(latestMessage.body)).toBeVisible();
  expect(
    rpc.mock.calls.filter(([name]) => name === "chat_history_context"),
  ).toHaveLength(2);
  expect(rpc.mock.calls.some(([name]) => name === "chat_history_page")).toBe(
    false,
  );
  view.unmount();
  client.clear();
});

it("keeps an open transcript stable while editing the search input", () => {
  const formatMessageTime = vi.spyOn(dates, "dateTime");
  populatedThread(undefined, 80);
  expect(screen.getByText("Fictional message 79")).toBeVisible();
  expect(formatMessageTime.mock.calls.length).toBeGreaterThanOrEqual(80);

  fireEvent.click(
    screen.getByText("Suche, angeheftete Nachrichten & Hinweise"),
  );
  formatMessageTime.mockClear();
  const search = screen.getByRole("searchbox", {
    name: "Nachrichten durchsuchen",
  });
  fireEvent.change(search, { target: { value: "Fictional" } });
  expect(search).toHaveValue("Fictional");
  expect(screen.getByText("Fictional message 79")).toBeVisible();
  expect(formatMessageTime).not.toHaveBeenCalled();
});

const olderMessage = {
  ...latestMessage,
  id: "older",
  body: "An earlier message from the next page",
  created_at: "2026-01-01T07:01:00Z",
};

function historyScroller() {
  const pane = screen.getByRole("region", { name: "Nachrichtenverlauf" });
  Object.defineProperties(pane, {
    scrollHeight: { value: 900 },
    clientHeight: { value: 300 },
  });
  const scroll = (top: number) => {
    pane.scrollTop = top;
    fireEvent.scroll(pane);
  };
  return { pane, scroll };
}

it("restores the unfiltered transcript position and leaves unseen messages unread after a search", async () => {
  vi.spyOn(document, "visibilityState", "get").mockReturnValue("visible");
  const { client } = populatedThread(undefined, 20);
  const { pane, scroll } = historyScroller();
  const key = ["chat-messages", "actor", "room", ""];
  await waitFor(() =>
    expect(rpc).toHaveBeenCalledWith("mark_chat_read", {
      p_room_id: "room",
      p_message_id: latestMessage.id,
      p_muted: null,
    }),
  );
  scroll(420);
  client.setQueryData([...key.slice(0, -1), "earlier"], {
    pages: [[olderMessage]],
    pageParams: [null],
  });
  fireEvent.click(
    screen.getByText("Suche, angeheftete Nachrichten & Hinweise"),
  );
  const searchbox = screen.getByRole("searchbox", {
    name: "Nachrichten durchsuchen",
  });
  fireEvent.change(searchbox, { target: { value: "earlier" } });
  fireEvent.submit(searchbox.closest("form")!);
  expect(await screen.findByText(olderMessage.body)).toBeVisible();
  expect(pane.scrollTop).toBe(0);
  scroll(600);
  const arrived = {
    ...latestMessage,
    id: "arrived-during-search",
    created_at: "2026-01-01T08:02:00Z",
    body: "New message from while searching",
  };
  client.setQueryData<{ pages: ChatMessage[][]; pageParams: unknown[] }>(
    key,
    (data) => ({
      ...data!,
      pages: [[arrived, ...data!.pages[0]]],
    }),
  );
  fireEvent.change(searchbox, { target: { value: "" } });
  fireEvent.submit(searchbox.closest("form")!);
  expect(await screen.findByText(arrived.body)).toBeVisible();
  expect(pane.scrollTop).toBe(420);
  expect(
    rpc.mock.calls.filter(([name]) => name === "mark_chat_read"),
  ).toHaveLength(1);
  expect(
    screen.getByRole("button", { name: "Zu neuen Nachrichten" }),
  ).toBeVisible();
  client.clear();
});

it("removes editing at the next actual deadline without a recurring transcript timer", async () => {
  vi.useFakeTimers();
  try {
    const timer = vi.spyOn(window, "setTimeout");
    const interval = vi.spyOn(window, "setInterval");
    const { client } = populatedThread();
    expect(interval.mock.calls.some(([, delay]) => delay === 30_000)).toBe(
      false,
    );
    const key = ["chat-messages", "actor", "room", ""];
    await act(async () => {
      client.setQueryData(key, {
        pages: [
          [
            {
              ...latestMessage,
              sender_id: "actor",
              created_at: new Date(
                Date.now() - (15 * 60_000 - 1_000),
              ).toISOString(),
            },
          ],
        ],
        pageParams: [null],
      });
      await vi.advanceTimersByTimeAsync(10);
    });
    expect(
      screen.getByRole("button", { name: "Nachricht bearbeiten" }),
    ).toBeVisible();
    expect(
      timer.mock.calls.some(
        ([, delay]) =>
          typeof delay === "number" && delay >= 990 && delay <= 1_000,
      ),
    ).toBe(true);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1_000);
    });
    expect(
      screen.queryByRole("button", { name: "Nachricht bearbeiten" }),
    ).not.toBeInTheDocument();
    client.clear();
  } finally {
    vi.restoreAllMocks();
    vi.useRealTimers();
  }
});

it("loads older history once on upward scroll and anchors a viewport that moved while loading", async () => {
  const { client } = populatedThread(undefined, 40);
  const { pane, scroll } = historyScroller();
  let finishPage!: () => void;
  const page = new Promise((resolve) => {
    finishPage = () => resolve({ data: [olderMessage], error: null });
  });
  rpc.mockImplementation(async (name: string) =>
    name === "chat_history_page" ? page : { data: {}, error: null },
  );
  const anchor = document.querySelector<HTMLElement>(
    '[data-message-id="earlier-39"]',
  )!;
  let contentTop = 56;
  vi.spyOn(anchor, "getBoundingClientRect").mockImplementation(
    () => ({ top: contentTop - pane.scrollTop }) as DOMRect,
  );
  const loads = () =>
    rpc.mock.calls.filter(([name]) => name === "chat_history_page");
  scroll(500);
  scroll(130);
  scroll(500);
  expect(loads()).toHaveLength(0);
  scroll(100);
  scroll(82);
  contentTop += 210;
  expect(loads()).toEqual([
    [
      "chat_history_page",
      expect.objectContaining({
        p_before_id: "earlier-39",
        p_before_at: "2026-01-01T07:21:00.000Z",
      }),
    ],
  ]);
  await act(async () => finishPage());
  expect(await screen.findByText(olderMessage.body)).toBeVisible();
  expect(pane.scrollTop).toBe(292);
  client.clear();
});

it("offers a manual retry after a temporary history error and stops automatic retries", async () => {
  const { client } = populatedThread(undefined, 40);
  const { scroll } = historyScroller();
  let requests = 0;
  rpc.mockImplementation(async (name: string) => {
    if (name === "chat_history_page") {
      requests++;
      return requests === 1
        ? { data: null, error: { message: "Gateway unavailable" }, status: 503 }
        : { data: [olderMessage], error: null };
    }
    return { data: {}, error: null };
  });
  scroll(500);
  scroll(75);
  const retry = await screen.findByRole("button", {
    name: "Weitere Ergebnisse erneut laden",
  });
  expect(screen.getByText(latestMessage.body)).toBeVisible();
  scroll(500);
  scroll(0);
  expect(requests).toBe(1);
  await userEvent.setup().click(retry);
  expect(await screen.findByText(olderMessage.body)).toBeVisible();
  expect(requests).toBe(2);
  client.clear();
});

it("continues once when a refresh replaces an in-flight request for older history", async () => {
  // Keep the seeded page fresh until this test explicitly invalidates it.
  vi.spyOn(Date, "now").mockReturnValue(Date.now());
  const key = ["chat-messages", "actor", "room", ""];
  const { client } = populatedThread(undefined, 40);
  const current = client.getQueryData<{ pages: ChatMessage[][] }>(key)!;
  let finishFirst!: () => void;
  let olderRequests = 0;
  rpc.mockImplementation(
    async (name: string, params: { p_before_id?: string }) => {
      if (name !== "chat_history_page") return { data: {}, error: null };
      if (!params.p_before_id) return { data: current.pages[0], error: null };
      olderRequests++;
      return olderRequests === 1
        ? new Promise((resolve) => {
            finishFirst = () => resolve({ data: [olderMessage], error: null });
          })
        : { data: [olderMessage], error: null };
    },
  );
  fireEvent.click(
    screen.getByRole("button", { name: "Ältere Nachrichten laden" }),
  );
  await waitFor(() => expect(olderRequests).toBe(1));
  await act(async () => {
    await client.invalidateQueries({ queryKey: key });
    finishFirst();
  });
  expect(await screen.findByText(olderMessage.body)).toBeVisible();
  expect(olderRequests).toBe(2);
  client.clear();
});

it("removes visible messages when an older history page is denied", async () => {
  rpc.mockImplementation(async (name: string) =>
    name === "chat_history_page"
      ? { data: null, error: { code: "42501" }, status: 403 }
      : { data: null, error: null },
  );
  const { client } = populatedThread(undefined, 40);
  const { scroll } = historyScroller();
  expect(screen.getByText(latestMessage.body)).toBeVisible();
  scroll(480);
  scroll(0);
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Du hast keinen Zugriff mehr auf diese Unterhaltung.",
  );
  expect(screen.queryByText(latestMessage.body)).not.toBeInTheDocument();
  client.clear();
});

it("keeps a failed read receipt retryable without a rerender request loop", async () => {
  vi.spyOn(document, "visibilityState", "get").mockReturnValue("visible");
  rpc
    .mockResolvedValueOnce({
      data: null,
      error: { message: "Uncertain network result" },
    })
    .mockResolvedValue({ data: null, error: null });
  const user = userEvent.setup();
  const { view, element, client } = populatedThread();
  await screen.findByRole("alert");
  for (let i = 0; i < 4; i++) view.rerender(element());
  expect(rpc).toHaveBeenCalledTimes(1);
  await user.click(screen.getByRole("button", { name: "Erneut versuchen" }));
  await waitFor(() => expect(rpc).toHaveBeenCalledTimes(2));
  expect(rpc).toHaveBeenLastCalledWith("mark_chat_read", {
    p_room_id: "room",
    p_message_id: "latest",
    p_muted: null,
  });
  await waitFor(() =>
    expect(screen.queryByRole("alert")).not.toBeInTheDocument(),
  );
  view.rerender(element());
  expect(rpc).toHaveBeenCalledTimes(2);
  client.clear();
});
it("retries the failed receipt without marking a newer unseen message", async () => {
  vi.spyOn(document, "visibilityState", "get").mockReturnValue("visible");
  rpc
    .mockResolvedValueOnce({
      data: null,
      error: { message: "Uncertain network result" },
    })
    .mockResolvedValue({ data: null, error: null });
  const { client } = populatedThread();
  await screen.findByRole("alert");
  const pane = document.querySelector<HTMLElement>(".chat-message-scroll")!;
  Object.defineProperties(pane, {
    scrollHeight: { value: 900 },
    clientHeight: { value: 300 },
  });
  fireEvent.scroll(pane);
  const key = ["chat-messages", "actor", "room", ""];
  const data = client.getQueryData<{
    pages: ChatMessage[][];
    pageParams: unknown[];
  }>(key)!;
  await act(async () => {
    client.setQueryData(key, {
      pages: [
        [
          {
            ...data.pages[0]![0]!,
            id: "new",
            created_at: "2026-01-01T08:01:00Z",
          },
          ...data.pages[0]!,
        ],
      ],
      pageParams: [null],
    });
  });
  await screen.findByRole("button", { name: "Zu neuen Nachrichten" });
  await userEvent.click(
    screen.getByRole("button", { name: "Erneut versuchen" }),
  );
  await waitFor(() => expect(rpc).toHaveBeenCalledTimes(2));
  expect(rpc).toHaveBeenLastCalledWith("mark_chat_read", {
    p_room_id: "room",
    p_message_id: "latest",
    p_muted: null,
  });
  client.clear();
});

it("retries the same failed latest read receipt after reconnecting", async () => {
  vi.spyOn(document, "visibilityState", "get").mockReturnValue("visible");
  let online = true;
  vi.spyOn(navigator, "onLine", "get").mockImplementation(() => online);
  rpc
    .mockResolvedValueOnce({
      data: null,
      error: { message: "Transport failed" },
    })
    .mockResolvedValue({ data: null, error: null });
  const { client } = populatedThread();
  await screen.findByRole("alert");
  await act(async () => {
    online = false;
    window.dispatchEvent(new Event("offline"));
  });
  await act(async () => {
    online = true;
    window.dispatchEvent(new Event("online"));
  });
  await waitFor(() => expect(rpc).toHaveBeenCalledTimes(2));
  client.clear();
});
it("marks a message received in a hidden tab only after the tab becomes visible", async () => {
  let visibility: DocumentVisibilityState = "hidden";
  vi.spyOn(document, "visibilityState", "get").mockImplementation(
    () => visibility,
  );
  rpc.mockResolvedValue({ data: null, error: null });
  const { client } = populatedThread();
  expect(rpc).not.toHaveBeenCalled();
  await act(async () => {
    visibility = "visible";
    document.dispatchEvent(new Event("visibilitychange"));
  });
  await waitFor(() => expect(rpc).toHaveBeenCalledTimes(1));
  client.clear();
});

it("clears only the manual flag for an empty visible room and retries an unconfirmed clear", async () => {
  vi.spyOn(document, "visibilityState", "get").mockReturnValue("visible");
  let readAttempts = 0;
  rpc.mockImplementation(async (name: string) => {
    if (name === "clear_chat_manual_unread") {
      readAttempts++;
      return readAttempts === 1
        ? { data: null, error: { message: "Network error" } }
        : { data: null, error: null };
    }
    return {
      data: name === "chat_topic_pinned_messages" ? [] : null,
      error: null,
    };
  });
  const client = new QueryClient({
    defaultOptions: {
      queries: { retry: false, staleTime: Infinity },
      mutations: { retry: false },
    },
  });
  client.setQueryData(["profile", "actor"], { time_zone: "Europe/Berlin" });
  client.setQueryData(["chat-messages", "actor", "empty-room", ""], {
    pages: [[]],
    pageParams: [null],
  });
  const room: ChatRoom = {
    id: "empty-room",
    kind: "topic",
    title: "Fictional empty room",
    job_id: null,
    owner_id: "peer",
    unread_count: 0,
    last_message_at: null,
    muted: false,
    manual_unread: true,
  };
  const view = render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <ChatThread
          actor="actor"
          room={room}
          canManageCourses={false}
          onBack={() => undefined}
        />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  await screen.findByRole("alert");
  expect(
    rpc.mock.calls.filter(([name]) => name === "clear_chat_manual_unread"),
  ).toEqual([["clear_chat_manual_unread", { p_room_id: "empty-room" }]]);
  await userEvent
    .setup()
    .click(screen.getByRole("button", { name: "Erneut versuchen" }));
  await waitFor(() =>
    expect(
      rpc.mock.calls.filter(([name]) => name === "clear_chat_manual_unread"),
    ).toEqual([
      ["clear_chat_manual_unread", { p_room_id: "empty-room" }],
      ["clear_chat_manual_unread", { p_room_id: "empty-room" }],
    ]),
  );
  view.unmount();
  client.clear();
});

it("does not clear an empty unread room in a hidden tab", async () => {
  vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");
  const client = new QueryClient({
    defaultOptions: {
      queries: { retry: false, staleTime: Infinity },
      mutations: { retry: false },
    },
  });
  client.setQueryData(["profile", "actor"], { time_zone: "Europe/Berlin" });
  client.setQueryData(["chat-messages", "actor", "empty-room", ""], {
    pages: [[]],
    pageParams: [null],
  });
  const room: ChatRoom = {
    id: "empty-room",
    kind: "topic",
    title: "Fictional empty room",
    job_id: null,
    owner_id: "peer",
    unread_count: 0,
    last_message_at: null,
    muted: false,
    manual_unread: true,
  };
  const view = render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <ChatThread
          actor="actor"
          room={room}
          canManageCourses={false}
          onBack={() => undefined}
        />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  expect(
    rpc.mock.calls.filter(([name]) => name === "clear_chat_manual_unread"),
  ).toEqual([]);
  view.unmount();
  client.clear();
});

it("does not clear an empty unread room offline and retries when connectivity returns", async () => {
  vi.spyOn(document, "visibilityState", "get").mockReturnValue("visible");
  let online = false;
  vi.spyOn(navigator, "onLine", "get").mockImplementation(() => online);
  const client = new QueryClient({
    defaultOptions: {
      queries: { retry: false, staleTime: Infinity },
      mutations: { retry: false },
    },
  });
  client.setQueryData(["profile", "actor"], { time_zone: "Europe/Berlin" });
  client.setQueryData(["chat-messages", "actor", "empty-room", ""], {
    pages: [[]],
    pageParams: [null],
  });
  const room: ChatRoom = {
    id: "empty-room",
    kind: "topic",
    title: "Fictional empty room",
    job_id: null,
    owner_id: "peer",
    unread_count: 0,
    last_message_at: null,
    muted: false,
    manual_unread: true,
  };
  const view = render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <ChatThread
          actor="actor"
          room={room}
          canManageCourses={false}
          onBack={() => undefined}
        />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  expect(rpc).not.toHaveBeenCalled();
  await act(async () => {
    online = true;
    window.dispatchEvent(new Event("online"));
  });
  await waitFor(() =>
    expect(rpc).toHaveBeenCalledWith("clear_chat_manual_unread", {
      p_room_id: "empty-room",
    }),
  );
  view.unmount();
  client.clear();
});

it("keeps a reply from search after a scoped read and retracts it on denial", async () => {
  const user = userEvent.setup();
  const historical = {
    ...latestMessage,
    id: "32820261-547f-446e-8ef2-be6c361d94a6",
    body: "Fictional older search result",
  };
  let release:
    ((response: { data: ChatMessage[]; error: null }) => void) | undefined;
  const held = new Promise<{ data: ChatMessage[]; error: null }>((resolve) => {
    release = resolve;
  });
  let allowed = true;
  rpc.mockImplementation(async (name: string) => {
    if (name === "chat_history_context")
      return allowed
        ? held
        : { data: null, error: { code: "42501" }, status: 403 };
    return { data: [], error: null };
  });
  const { client, view } = populatedThread();
  const key = ["chat-messages", "actor", "room"];
  client.setQueryData([...key, "older"], {
    pages: [[historical]],
    pageParams: [null],
  });
  await user.click(
    screen.getByText("Suche, angeheftete Nachrichten & Hinweise"),
  );
  const search = screen.getByRole("searchbox", {
    name: "Nachrichten durchsuchen",
  });
  fireEvent.change(search, { target: { value: "older" } });
  fireEvent.submit(search.closest("form")!);
  await user.click(
    await screen.findByRole("button", { name: "Auf Nachricht antworten" }),
  );
  expect(screen.getAllByText(historical.body)).toHaveLength(2);
  expect(rpc).not.toHaveBeenCalledWith(
    "chat_history_context",
    expect.anything(),
  );

  await user.click(screen.getByRole("button", { name: "Suche aufheben" }));
  const send = screen.getByRole("button", { name: "Nachricht senden" });
  expect(send).toBeDisabled();
  expect(screen.queryByText(historical.body)).not.toBeInTheDocument();
  await waitFor(() =>
    expect(rpc).toHaveBeenCalledWith("chat_history_context", {
      p_room_id: "room",
      p_message_id: historical.id,
    }),
  );
  release?.({ data: [historical], error: null });
  expect(await screen.findByText(historical.body)).toBeVisible();
  expect(send).toBeEnabled();

  allowed = false;
  await act(async () => {
    await client.refetchQueries({
      queryKey: [...key, "context", historical.id],
    });
  });
  expect(
    await screen.findByText("Die ursprüngliche Nachricht ist nicht verfügbar."),
  ).toBeVisible();
  expect(screen.queryByText(historical.body)).not.toBeInTheDocument();
  expect(send).toBeDisabled();
  view.unmount();
  client.clear();
});

it("hides the retained reply target when a refreshed history page is rejected as stale", async () => {
  vi.spyOn(document, "visibilityState", "get").mockReturnValue("visible");
  rpc.mockImplementation(async (name: string) => {
    if (name === "chat_history_page")
      return { data: null, error: { code: "40001" } };
    return { data: null, error: null };
  });
  const { client, view } = populatedThread();
  await userEvent
    .setup()
    .click(screen.getByRole("button", { name: "Auf Nachricht antworten" }));
  expect(screen.getAllByText("Confirmed fictional message")).toHaveLength(2);
  await act(async () => {
    await client.refetchQueries({
      queryKey: ["chat-messages", "actor", "room", ""],
    });
  });
  await screen.findByRole("alert");
  expect(
    screen.queryByText("Confirmed fictional message"),
  ).not.toBeInTheDocument();
  expect(
    screen.getByText("Die ursprüngliche Nachricht ist nicht verfügbar."),
  ).toBeVisible();
  expect(
    screen.getByRole("button", { name: "Nachricht senden" }),
  ).toBeDisabled();
  view.unmount();
  client.clear();
});

it("holds the scroll position and read cursor while new messages arrive above the end", async () => {
  vi.spyOn(document, "visibilityState", "get").mockReturnValue("visible");
  const { client } = populatedThread();
  await waitFor(() =>
    expect(rpc).toHaveBeenCalledWith(
      "mark_chat_read",
      expect.objectContaining({ p_message_id: "latest" }),
    ),
  );
  const pane = document.querySelector<HTMLElement>(".chat-message-scroll")!;
  Object.defineProperties(pane, {
    scrollHeight: { value: 900 },
    clientHeight: { value: 300 },
  });
  fireEvent.scroll(pane);
  rpc.mockClear();
  const key = ["chat-messages", "actor", "room", ""];
  const data = client.getQueryData<{
    pages: ChatMessage[][];
    pageParams: unknown[];
  }>(key)!;
  await act(async () => {
    client.setQueryData(key, {
      pages: [
        [
          {
            ...data.pages[0]![0]!,
            id: "new",
            created_at: "2026-01-01T08:01:00Z",
          },
          ...data.pages[0]!,
        ],
      ],
      pageParams: [null],
    });
  });
  const jump = await screen.findByRole("button", {
    name: "Zu neuen Nachrichten",
  });
  expect(pane.scrollTop).toBe(0);
  expect(rpc).not.toHaveBeenCalled();
  await userEvent.click(jump);
  await waitFor(() =>
    expect(rpc).toHaveBeenCalledWith(
      "mark_chat_read",
      expect.objectContaining({ p_message_id: "new" }),
    ),
  );
  client.clear();
});

it("focuses and highlights the requested authorised message", async () => {
  const { client } = populatedThread("latest");
  await waitFor(() => {
    const message = document.querySelector('[data-message-id="latest"]');
    expect(message).toHaveAttribute("data-highlighted", "true");
    expect(message).toHaveFocus();
  });
  client.clear();
});
