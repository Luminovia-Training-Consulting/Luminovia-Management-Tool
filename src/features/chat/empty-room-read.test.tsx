/** Empty topic read markers with mocked RPCs, tab visibility and connectivity. */
import { afterEach, expect, it, vi } from "vitest";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import { ChatThread } from "./thread";
import type { ChatRoom } from "./types";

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
  useChatRealtime: () => ({
    status: "connected",
    revoked: false,
    refreshAfterSend: () => undefined,
  }),
}));
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  rpc.mockReset().mockResolvedValue({ data: [], error: null });
});
const clears = () =>
  rpc.mock.calls.filter(([name]) => name === "clear_chat_manual_unread");

const ownRoom: ChatRoom = {
  id: "room",
  kind: "topic",
  title: "Fictional",
  job_id: null,
  owner_id: "actor",
  unread_count: 0,
  last_message_at: null,
  muted: false,
  manual_unread: true,
};

const peerRoom: ChatRoom = {
  ...ownRoom,
  id: "empty-room",
  owner_id: "peer",
  title: "Fictional empty room",
};

/** Give each mounted topic an independent cache with a confirmed empty history. */
function setup(room = ownRoom) {
  const client = new QueryClient({
    defaultOptions: {
      queries: { retry: false, staleTime: Infinity },
      mutations: { retry: false },
    },
  });
  client.setQueryData(["profile", "actor"], { time_zone: "UTC" });
  client.setQueryData(["chat-messages", "actor", room.id, ""], {
    pages: [[]],
    pageParams: [null],
  });
  const element = () => (
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <ChatThread
          actor="actor"
          room={room}
          canManageCourses={false}
          onBack={() => undefined}
        />
      </MemoryRouter>
    </QueryClientProvider>
  );
  return { client, element, view: render(element()) };
}

it("confirms the empty-room marker only once when visible, without a read cursor", async () => {
  vi.spyOn(document, "visibilityState", "get").mockReturnValue("visible");
  const { client, view, element } = setup();
  await waitFor(() =>
    expect(rpc).toHaveBeenCalledWith("clear_chat_manual_unread", {
      p_room_id: "room",
    }),
  );
  for (let i = 0; i < 3; i++) view.rerender(element());
  expect(clears()).toHaveLength(1);
  client.clear();
});
it("waits for visibility and online state before confirming", async () => {
  let visible: DocumentVisibilityState = "hidden",
    online = false;
  vi.spyOn(document, "visibilityState", "get").mockImplementation(
    () => visible,
  );
  vi.spyOn(navigator, "onLine", "get").mockImplementation(() => online);
  const { client } = setup();
  expect(clears()).toHaveLength(0);
  await act(async () => {
    visible = "visible";
    document.dispatchEvent(new Event("visibilitychange"));
  });
  expect(clears()).toHaveLength(0);
  await act(async () => {
    online = true;
    window.dispatchEvent(new Event("online"));
  });
  await waitFor(() => expect(clears()).toHaveLength(1));
  client.clear();
});

it.each([
  { room: ownRoom, error: { code: "network" }, success: [] },
  { room: peerRoom, error: { message: "Network error" }, success: null },
])(
  "retries an uncertain manual clear in $room.id only on explicit request",
  async ({ room, error, success }) => {
    vi.spyOn(document, "visibilityState", "get").mockReturnValue("visible");
    let attempts = 0;
    rpc.mockImplementation(async (name: string) => {
      if (name !== "clear_chat_manual_unread") return { data: [], error: null };
      return attempts++ === 0
        ? { data: null, error }
        : { data: success, error: null };
    });
    const user = userEvent.setup();
    const { client, view, element } = setup(room);
    await screen.findByRole("alert");
    for (let i = 0; i < 3; i++) view.rerender(element());
    const clear = ["clear_chat_manual_unread", { p_room_id: room.id }];
    expect(clears()).toEqual([clear]);
    await user.click(screen.getByRole("button", { name: "Erneut versuchen" }));
    await waitFor(() => expect(clears()).toEqual([clear, clear]));
    view.unmount();
    client.clear();
  },
);

it("does not clear an empty unread room in a hidden tab", async () => {
  vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");
  const { client, view } = setup(peerRoom);
  expect(clears()).toEqual([]);
  view.unmount();
  client.clear();
});

it("does not clear an empty unread room offline and retries when connectivity returns", async () => {
  vi.spyOn(document, "visibilityState", "get").mockReturnValue("visible");
  let online = false;
  vi.spyOn(navigator, "onLine", "get").mockImplementation(() => online);
  const { client, view } = setup(peerRoom);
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
