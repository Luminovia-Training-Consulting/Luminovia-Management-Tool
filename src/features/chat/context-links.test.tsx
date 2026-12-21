/** Check communication navigation and legacy links against the existing knowledge permissions. */
import { afterEach, expect, it, vi } from "vitest";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes, useLocation } from "react-router-dom";
import {
  CommunicationWorkspace,
  LegacyForumRoute,
} from "../../app/section-hubs";
import { ChatPage } from "./chat";
import type { ChatDirectoryFacet } from "./api";
import type { ChatRoom } from "./types";
import i18n from "../../lib/i18n";

const state = vi.hoisted(() => ({
  actor: "fictional-forum-contact",
  canAuthor: true,
  roles: ["client"] as string[],
  rooms: [] as ChatRoom[],
  facets: [] as ChatDirectoryFacet[],
  loadFacets: vi.fn(),
  openContact: vi.fn(),
  openLounge: vi.fn(),
}));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: state.actor } } }),
}));
vi.mock("../../lib/online", () => ({
  requireOnline: () => undefined,
  useOnline: () => true,
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    rpc: async (name: string) => {
      if (name === "knowledge_access")
        return { data: { can_author: state.canAuthor }, error: null };
      if (name === "create_dm") return await state.openContact();
      if (name === "ensure_general_chat") return await state.openLounge();
      return { data: [], error: null };
    },
  }),
}));
vi.mock("../../lib/queries", () => ({
  permissionsQuery: () => ({
    queryKey: ["permissions"],
    queryFn: async () => [],
  }),
  profileQuery: () => ({ queryKey: ["profile"], queryFn: async () => null }),
  userRolesQuery: () => ({
    queryKey: ["roles"],
    queryFn: async () => state.roles,
  }),
}));
vi.mock("../knowledge/api", () => ({
  knowledgeAccessQuery: () => ({
    queryKey: ["knowledge-access"],
    queryFn: async () => ({ can_author: state.canAuthor }),
  }),
}));
vi.mock("./api", async (original) => ({
  ...(await original<typeof import("./api")>()),
  chatDirectoryFiltersQuery: (actor: string) => ({
    queryKey: ["directory-filters", actor],
    queryFn: async () => state.loadFacets(),
    retry: false,
  }),
  chatContactsQuery: (actor: string) => ({
    queryKey: ["chat-contacts", actor],
    queryFn: async () => [],
  }),
  chatRoomPinsQuery: (actor: string) => ({
    queryKey: ["chat-room-preferences", actor, "pins"],
    queryFn: async () => [],
  }),
  chatRoomArchivesQuery: (actor: string) => ({
    queryKey: ["chat-room-preferences", actor, "archives"],
    queryFn: async () =>
      state.rooms
        .filter(({ personal_archived }) => personal_archived)
        .map(({ id }) => id),
  }),
  chatRoomsQuery: (actor: string) => ({
    queryKey: ["chat-rooms", actor],
    queryFn: async () => state.rooms,
  }),
}));

vi.mock("./thread", () => ({
  ChatThread: ({
    room,
    draft,
    onDraftChange,
  }: {
    room: ChatRoom;
    draft?: string;
    onDraftChange: (value: string) => void;
  }) => (
    <>
      <h2>Open: {room.title}</h2>
      <textarea
        aria-label="Fictional draft"
        defaultValue={draft}
        onChange={(event) => onDraftChange(event.target.value)}
      />
    </>
  ),
}));

const clients: QueryClient[] = [];
afterEach(() => {
  cleanup();
  localStorage.clear();
  state.actor = "fictional-forum-contact";
  clients.forEach((client) => client.clear());
  clients.length = 0;
  state.rooms = [];
  state.facets = [];
  state.loadFacets.mockReset();
  state.openContact.mockReset();
  state.openLounge.mockReset();
  vi.clearAllMocks();
});

function ForumLocation() {
  const { pathname, search, hash } = useLocation();
  return <h1>{pathname + search + hash}</h1>;
}

function renderPage(path = "/chats") {
  const client = new QueryClient();
  if (!state.loadFacets.getMockImplementation())
    state.loadFacets.mockImplementation(() => state.facets);
  clients.push(client);
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[path]}>
        <Routes>
          <Route path="/chats" element={<CommunicationWorkspace />}>
            <Route index element={<ChatPage />} />
            <Route path="forum" element={<ForumLocation />} />
          </Route>
          <Route path="/forum" element={<LegacyForumRoute />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return client;
}

it("shows the canonical forum link only to actors allowed by knowledge_access", async () => {
  state.canAuthor = true;
  state.roles = ["client"];
  renderPage();
  expect(
    await screen.findByRole("link", { name: /^Forum(?: |$)/ }),
  ).toHaveAttribute("href", "/chats/forum");

  cleanup();
  state.canAuthor = false;
  renderPage();
  await screen.findByRole("heading", { name: "Chats" });
  expect(
    screen.queryByRole("link", { name: /^Forum(?: |$)/ }),
  ).not.toBeInTheDocument();
});

it("preserves the thread and fragment from a legacy forum link", async () => {
  state.canAuthor = true;
  renderPage("/forum?thread=fixture#reply");
  await screen.findByRole("heading", {
    name: "/chats/forum?thread=fixture#reply",
  });
  expect(screen.getByRole("link", { name: /^Forum(?: |$)/ })).toHaveAttribute(
    "aria-current",
    "page",
  );
});

it("shows 404 without mounting chats or the forum when forum access is unavailable", async () => {
  state.canAuthor = false;
  renderPage("/chats/forum?thread=fixture");
  await screen.findByRole("heading", {
    name: "Diese Seite wurde nicht gefunden.",
  });
  expect(
    screen.queryByRole("heading", { name: "Chats" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("heading", { name: "/chats/forum?thread=fixture" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("link", { name: /^Forum(?: |$)/ }),
  ).not.toBeInTheDocument();
});

it("filters active or archived chats by category and identity without replacing the open conversation", async () => {
  await i18n.changeLanguage("en");
  const makeRoom = (
    id: string,
    title: string,
    kind: ChatRoom["kind"],
    archived = false,
  ): ChatRoom => ({
    id,
    title,
    kind,
    personal_archived: archived,
    job_id: null,
    owner_id: null,
    unread_count: 0,
    muted: false,
    last_message_at: null,
  });
  state.rooms = [
    makeRoom("course-room", "Room A", "lecturer_course"),
    makeRoom("staff-room", "Room B", "dm"),
    makeRoom("lecturer-room", "Room C", "dm", true),
    makeRoom("other-room", "Room D", "lecturer_course"),
  ];
  state.facets = [
    {
      room_id: "course-room",
      category: "course",
      facet_key: "one",
      label: "Network basics",
    },
    {
      room_id: "course-room",
      category: "company",
      facet_key: "org-a",
      label: "Fictional Training",
    },
    {
      room_id: "other-room",
      category: "course",
      facet_key: "two",
      label: "Linux basics",
    },
    {
      room_id: "other-room",
      category: "company",
      facet_key: "org-b",
      label: "Fictional Academy",
    },
    {
      room_id: "staff-room",
      category: "staff",
      facet_key: "sam",
      label: "Sam Example",
    },
    {
      room_id: "lecturer-room",
      category: "lecturer",
      facet_key: "alex",
      label: "Alex Example",
    },
    {
      room_id: "lecturer-room",
      category: "company",
      facet_key: "org-c",
      label: "Fictional Archived Company",
    },
    {
      room_id: "revoked-room",
      category: "company",
      facet_key: "hidden",
      label: "Unlisted company",
    },
  ];
  renderPage("/chats?room=course-room");
  const user = userEvent.setup();
  const filters = screen.getByRole("button", { name: /^Filters$/ });
  expect(filters).toHaveAttribute("aria-expanded", "false");
  expect(screen.queryByRole("combobox", { name: "Filter by" })).toBeNull();
  await user.click(filters);
  const category = await screen.findByRole("combobox", { name: "Filter by" });
  await waitFor(() => expect(category).toBeEnabled());
  await user.selectOptions(category, "company");
  expect(screen.queryByRole("option", { name: "Unlisted company" })).toBeNull();
  await user.selectOptions(screen.getByLabelText("Select company"), "org-b");
  expect(screen.getByRole("button", { name: /^Room D/ })).toBeVisible();
  expect(screen.queryByRole("button", { name: /^Room A/ })).toBeNull();
  expect(screen.getByRole("heading", { name: "Open: Room A" })).toBeVisible();
  await user.keyboard("{Escape}");
  expect(filters).toHaveFocus();
  expect(filters).toHaveAttribute("aria-expanded", "false");
  expect(screen.getByRole("button", { name: /^Room D/ })).toBeVisible();
  await user.click(filters);

  await user.selectOptions(category, "course");
  await user.selectOptions(screen.getByLabelText("Select course"), "one");
  expect(screen.getByRole("button", { name: /^Room A/ })).toBeVisible();
  expect(screen.queryByRole("button", { name: /^Room D/ })).toBeNull();

  await user.selectOptions(category, "staff");
  await user.type(
    screen.getByRole("searchbox", { name: "Search conversations" }),
    "Sam Example",
  );
  expect(screen.getByRole("button", { name: /^Room B/ })).toBeVisible();
  expect(filters).toHaveAttribute("aria-expanded", "false");
  await user.click(filters);
  expect(category).toHaveValue("staff");
  await user.selectOptions(category, "lecturer");
  expect(
    screen.getByRole("heading", { name: "No matching conversations" }),
  ).toBeVisible();
  await user.click(screen.getByRole("button", { name: "Clear filters" }));
  await user.click(screen.getByRole("button", { name: "Archived" }));
  await user.click(filters);
  await user.selectOptions(category, "lecturer");
  await user.selectOptions(screen.getByLabelText("Select lecturer"), "alex");
  expect(screen.getByRole("button", { name: /^Room C/ })).toBeVisible();
  expect(screen.getByRole("heading", { name: "Open: Room A" })).toBeVisible();

  await user.click(screen.getByRole("button", { name: "Active" }));
  await user.click(filters);
  await user.selectOptions(category, "company");
  await user.selectOptions(screen.getByLabelText("Select company"), "org-b");
  await user.click(screen.getByRole("button", { name: "Archived" }));
  await user.click(filters);
  expect(screen.queryByRole("button", { name: /^Room C/ })).toBeNull();
  expect(
    screen.getByRole("option", {
      name: "Selection unavailable in this view",
    }),
  ).toBeDisabled();
  await user.click(screen.getByRole("button", { name: "Clear filters" }));
  expect(screen.getByRole("button", { name: /^Room C/ })).toBeVisible();
});

it("leaves an empty saved archive by pressing Archived again without losing Unread", async () => {
  await i18n.changeLanguage("en");
  state.rooms = [
    {
      id: "active",
      title: "Active conversation",
      unread_count: 2,
      manual_unread: false,
      kind: "dm",
      job_id: null,
      owner_id: null,
      muted: false,
      last_message_at: null,
      personal_archived: false,
    },
  ];
  const user = userEvent.setup();
  renderPage();
  await screen.findByText("Active conversation");
  await user.click(screen.getByRole("button", { name: "Unread" }));
  await user.click(screen.getByRole("button", { name: "Archived" }));
  cleanup();
  renderPage();
  const archive = await screen.findByRole("button", { name: "Archived" });
  expect(archive).toHaveAttribute("aria-pressed", "true");
  expect(screen.queryByText("Active conversation")).toBeNull();
  await user.click(archive);
  expect(archive).toHaveAttribute("aria-pressed", "false");
  expect(screen.getByRole("button", { name: "Active" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  expect(screen.getByRole("button", { name: "Unread" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  expect(await screen.findByText("Active conversation")).toBeVisible();
  cleanup();
  renderPage();
  expect(await screen.findByText("Active conversation")).toBeVisible();
});

it("combines unread filters with room categories and remembers them only for the same account", async () => {
  await i18n.changeLanguage("en");
  state.rooms = [
    ["new", "Unseen messages", 2, false],
    ["flag", "Manually flagged", 0, true],
    ["read", "Already read", 0, false],
  ].map(([id, title, unread, manual]) => ({
    id: String(id),
    title: String(title),
    unread_count: Number(unread),
    manual_unread: Boolean(manual),
    kind: "dm",
    job_id: null,
    owner_id: null,
    muted: false,
    last_message_at: null,
    personal_archived: true,
  }));
  state.facets = state.rooms.map((room) => ({
    room_id: room.id,
    category: "staff",
    facet_key: "a8fbaa65-02e8-4cf9-ba55-69ef3879c240",
    label: "Course team",
  }));
  const user = userEvent.setup();
  renderPage();
  await user.click(await screen.findByRole("button", { name: "Archived" }));
  await user.click(screen.getByRole("button", { name: /^Filters$/ }));
  await user.selectOptions(
    screen.getByRole("combobox", { name: "Filter by" }),
    "staff",
  );
  const teamFilter = screen.getByRole("option", { name: "Course team" });
  await user.selectOptions(
    screen.getByRole("combobox", { name: "Select staff member" }),
    teamFilter,
  );
  await user.click(screen.getByRole("button", { name: "Unread" }));
  expect(await screen.findByText("Unseen messages")).toBeVisible();
  expect(screen.getByText("Manually flagged")).toBeVisible();
  expect(screen.queryByText("Already read")).toBeNull();

  cleanup();
  renderPage();
  expect(await screen.findByText("Manually flagged")).toBeVisible();
  expect(screen.getByRole("button", { name: "Archived" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  expect(screen.getByRole("button", { name: "Unread" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await user.click(screen.getByRole("button", { name: "Filters active" }));
  expect(screen.getByRole("combobox", { name: "Filter by" })).toHaveValue(
    "staff",
  );
  expect(
    screen.getByRole("combobox", { name: "Select staff member" }),
  ).toHaveValue("a8fbaa65-02e8-4cf9-ba55-69ef3879c240");
  cleanup();
  state.actor = "second-account";
  renderPage();
  expect(await screen.findByRole("button", { name: "Unread" })).toHaveAttribute(
    "aria-pressed",
    "false",
  );
  expect(screen.getByRole("button", { name: "Archived" })).toHaveAttribute(
    "aria-pressed",
    "false",
  );
});

it("keeps independent drafts when switching between two rooms", async () => {
  await i18n.changeLanguage("en");
  state.rooms = ["First room", "Second room"].map((title, index) => ({
    id: String(index),
    title,
    kind: "dm",
    job_id: null,
    owner_id: null,
    unread_count: 0,
    muted: false,
    last_message_at: null,
  }));
  const user = userEvent.setup();
  renderPage();
  await user.click(await screen.findByRole("button", { name: /^First room/ }));
  await user.type(
    screen.getByRole("textbox", { name: "Fictional draft" }),
    "First draft",
  );
  await user.click(screen.getByRole("button", { name: /^Second room/ }));
  expect(screen.getByRole("textbox", { name: "Fictional draft" })).toHaveValue(
    "",
  );
  await user.type(
    screen.getByRole("textbox", { name: "Fictional draft" }),
    "Second draft",
  );
  await user.click(screen.getByRole("button", { name: /^First room/ }));
  expect(screen.getByRole("textbox", { name: "Fictional draft" })).toHaveValue(
    "First draft",
  );
  await user.click(screen.getByRole("button", { name: /^Second room/ }));
  expect(screen.getByRole("textbox", { name: "Fictional draft" })).toHaveValue(
    "Second draft",
  );
  await i18n.changeLanguage("de");
});

it.each([true, false])(
  "opening a direct message respects later explicit navigation: %s",
  async (chooseRoom) => {
    await i18n.changeLanguage("en");
    state.canAuthor = true;
    state.rooms = [
      { id: "linked-room", title: "Linked conversation" },
      { id: "chosen-room", title: "Chosen conversation" },
    ].map(({ id, title }) => ({
      id,
      title,
      kind: "dm",
      job_id: null,
      owner_id: null,
      unread_count: 0,
      muted: false,
      last_message_at: null,
    }));
    let complete!: (result: { data: string; error: null }) => void;
    state.openContact.mockReturnValue(
      new Promise((resolve) => {
        complete = resolve;
      }),
    );
    const client = renderPage(
      "/chats?contact=47000000-0000-4000-8000-000000000001",
    );
    await waitFor(() => expect(state.openContact).toHaveBeenCalledTimes(1));
    if (chooseRoom) {
      await userEvent
        .setup()
        .click(await screen.findByText("Chosen conversation", { exact: true }));
      await screen.findByRole("heading", { name: "Open: Chosen conversation" });
    }
    await act(async () => complete({ data: "linked-room", error: null }));
    await waitFor(() =>
      expect(
        client
          .getMutationCache()
          .getAll()
          .map(({ state }) => state.status),
      ).toEqual(["success"]),
    );
    const expected = chooseRoom ? "Chosen conversation" : "Linked conversation";
    expect(
      await screen.findByRole("heading", { name: `Open: ${expected}` }),
    ).toBeVisible();
    expect(state.openContact).toHaveBeenCalledTimes(1);
  },
);

it("keeps the newer room and draft when the lecturer lounge opens slowly", async () => {
  await i18n.changeLanguage("en");
  state.roles = ["lecturer"];
  const room: ChatRoom = {
    id: "selected-room",
    title: "Current conversation",
    kind: "dm",
    job_id: null,
    owner_id: null,
    unread_count: 0,
    muted: false,
    last_message_at: null,
  };
  state.rooms = [room];
  let finish!: (value: { data: string; error: null }) => void;
  state.openLounge.mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        finish = resolve;
      }),
  );
  renderPage();
  const user = userEvent.setup();
  const lounge = await screen.findByRole("button", {
    name: "Open lecturer lounge",
  });
  await user.click(lounge);
  expect(lounge).toBeDisabled();
  await user.click(
    screen.getByRole("button", { name: /^Current conversation/ }),
  );
  await user.type(
    screen.getByRole("textbox", { name: "Fictional draft" }),
    "Unsent reply",
  );

  state.rooms = [
    ...state.rooms,
    { ...room, id: "lounge", title: "Lecturer lounge", kind: "general" },
  ];
  await act(async () => finish({ data: "lounge", error: null }));
  await waitFor(() => expect(lounge).toBeEnabled());
  expect(
    screen.getByRole("heading", { name: "Open: Current conversation" }),
  ).toBeVisible();
  expect(screen.getByRole("textbox", { name: "Fictional draft" })).toHaveValue(
    "Unsent reply",
  );
});

it("loads conversation facets only while the controls or label search need them", async () => {
  await i18n.changeLanguage("en");
  state.rooms = [
    {
      id: "room-with-facet",
      title: "Fictional group",
      kind: "dm",
      job_id: null,
      owner_id: null,
      unread_count: 0,
      muted: false,
      last_message_at: null,
    },
  ];
  state.facets = [
    {
      room_id: "room-with-facet",
      category: "course",
      facet_key: "fictional-course",
      label: "Workshop",
    },
  ];
  const client = renderPage();
  const user = userEvent.setup();

  expect(await screen.findByText("Fictional group")).toBeVisible();
  expect(state.loadFacets).not.toHaveBeenCalled();

  const search = screen.getByRole("searchbox", {
    name: "Search conversations",
  });
  await user.type(search, "Workshop");
  expect(await screen.findByText("Fictional group")).toBeVisible();
  expect(state.loadFacets).toHaveBeenCalledTimes(1);

  await user.clear(search);
  await act(() =>
    client.invalidateQueries({ queryKey: ["directory-filters"] }),
  );
  expect(state.loadFacets).toHaveBeenCalledTimes(1);

  await user.click(screen.getByRole("button", { name: "Filters" }));
  await waitFor(() => expect(state.loadFacets).toHaveBeenCalledTimes(2));
});

it("keeps an active conversation filter while its metadata fails and is retried", async () => {
  await i18n.changeLanguage("en");
  state.rooms = [
    {
      id: "room-to-filter",
      title: "Fictional staff chat",
      kind: "dm",
      job_id: null,
      owner_id: null,
      unread_count: 0,
      muted: false,
      last_message_at: null,
    },
  ];
  const facet = {
    room_id: "room-to-filter",
    category: "staff",
    facet_key: "target",
    label: "Fictional staff member",
  };
  let fail!: (error: Error) => void;
  state.loadFacets
    .mockImplementationOnce(
      () =>
        new Promise((_resolve, reject) => {
          fail = reject;
        }),
    )
    .mockResolvedValueOnce([facet]);
  localStorage.setItem(
    `luminovia.chat-directory.${state.actor}`,
    JSON.stringify({
      category: "staff",
      key: "target",
    }),
  );
  const client = renderPage();
  await waitFor(() => {
    expect(client.getQueryData(["chat-rooms", state.actor])).toEqual(
      state.rooms,
    );
    expect(fail).toBeTypeOf("function");
  });
  expect(screen.queryByText("Fictional staff chat")).toBeNull();

  await act(async () => fail(new Error("Unable to read metadata")));
  const retry = await screen.findByRole("button", { name: "Try again" });
  expect(screen.queryByText("Fictional staff chat")).toBeNull();
  await userEvent.click(retry);
  expect(await screen.findByText("Fictional staff chat")).toBeVisible();
});
