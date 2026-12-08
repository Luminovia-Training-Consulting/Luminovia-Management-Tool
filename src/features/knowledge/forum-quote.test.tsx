/** Forum navigation and server-confirmed quote behavior with fictional content and no real sessions. */
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { JSONContent } from "@tiptap/react";
import i18n from "../../lib/i18n";
import { documentText } from "./content";
import { ForumPage } from "./forum";

const fake = vi.hoisted(() => ({
  rpc: vi.fn(),
  from: vi.fn(),
  select: vi.fn(),
  eq: vi.fn(),
  is: vi.fn(),
  current: "visible",
  threadAccess: "visible",
  initialDeleted: false,
  canModerate: false,
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({ rpc: fake.rpc, from: fake.from }),
}));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: "actor" } } }),
}));
vi.mock("../../lib/queries", () => ({
  profileQuery: () => ({
    queryKey: ["profile"],
    queryFn: async () => ({ time_zone: "UTC" }),
  }),
}));
vi.mock("./editor-loader", () => ({
  KnowledgeEditor: ({
    value,
    onChange,
    label,
  }: {
    value: JSONContent;
    onChange?: (value: JSONContent) => void;
    label: string;
  }) => (
    <textarea
      aria-label={label}
      value={documentText(value).trim()}
      onChange={(e) =>
        onChange?.({
          type: "doc",
          content: [
            {
              type: "paragraph",
              content: [{ type: "text", text: e.target.value }],
            },
          ],
        })
      }
    />
  ),
}));
const textDoc = (value: string): JSONContent => ({
  type: "doc",
  content: [{ type: "paragraph", content: [{ type: "text", text: value }] }],
});
const thread = {
  id: "20350101-0000-4000-8000-000000000001",
  title: "Fictional discussion",
  category_id: "cat",
  category_label_de: "Thema",
  category_label_en: "Topic",
  owner_id: "other",
  owner_name: "Fictional",
  locked: false,
  pinned: false,
  archived: false,
  accepted_post_id: null,
  post_count: 1,
  subscribed: false,
  created_at: "2035-01-01T00:00:00Z",
  updated_at: "2035-01-01T00:00:00Z",
};
const post = {
  id: "post",
  thread_id: thread.id,
  author_id: "other",
  author_name: "Fictional",
  content: textDoc("Visible original"),
  created_at: "2035-01-01T00:00:00Z",
  edited_at: null,
  deleted_at: null,
  version: 1,
};
beforeEach(async () => {
  await i18n.changeLanguage("de");
  fake.current = "visible";
  fake.threadAccess = "visible";
  fake.initialDeleted = false;
  fake.canModerate = false;
  const exactPost = {
    select: fake.select,
    eq: fake.eq,
    is: fake.is,
    maybeSingle: async () => ({
      data:
        fake.current === "visible"
          ? {
              content: textDoc(
                "Current literal <script>alert(1)</script> javascript:alert(2)",
              ),
            }
          : null,
      error: fake.current === "revoked" ? { code: "42501" } : null,
    }),
  };
  fake.from.mockReturnValue(exactPost);
  fake.select.mockReturnValue(exactPost);
  fake.eq.mockReturnValue(exactPost);
  fake.is.mockReturnValue(exactPost);
  fake.rpc.mockImplementation(async (name: string) => {
    switch (name) {
      case "knowledge_access":
        return {
          data: { can_author: true, can_moderate_forum: fake.canModerate },
          error: null,
        };
      case "knowledge_categories":
        return { data: [], error: null };
      case "forum_threads_list":
        return { data: [thread], error: null };
      case "forum_thread":
        return {
          data: fake.threadAccess === "visible" ? thread : null,
          error: fake.threadAccess === "denied" ? { code: "42501" } : null,
        };
      case "forum_posts":
        return {
          data: [
            fake.initialDeleted
              ? {
                  ...post,
                  deleted_at: "2035-01-02T00:00:00Z",
                  content: textDoc(""),
                }
              : post,
          ],
          error: null,
        };
      case "add_forum_post":
        return { data: "saved", error: null };
      default:
        throw new Error(`Unexpected RPC ${name}`);
    }
  });
});
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

function view(id: string | null = thread.id, category?: string) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  const params = new URLSearchParams();
  if (id) params.set("thread", id);
  if (category) params.set("category", category);
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[`/forum?${params}`]}>
        <ForumPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return client;
}

it("focuses the loaded thread and reaches the visible accepted answer using the keyboard", async () => {
  const defaults = fake.rpc.getMockImplementation()!;
  const answer = { ...post, id: "answer", content: textDoc("Helpful reply") };
  fake.rpc.mockImplementation(async (name) => {
    if (name === "forum_thread")
      return { data: { ...thread, accepted_post_id: answer.id }, error: null };
    if (name === "forum_posts") return { data: [post, answer], error: null };
    return defaults(name);
  });
  const client = view();
  expect(
    await screen.findByRole("heading", { name: thread.title }),
  ).toHaveFocus();

  const jump = screen.getByRole("button", { name: "Zur hilfreichen Antwort" });
  jump.focus();
  await userEvent.keyboard("{Enter}");
  const target = screen.getByRole("article", { name: "Hilfreiche Antwort" });
  expect(target).toHaveFocus();
  expect(within(target).getByText("Helpful reply")).toBeVisible();
  client.clear();
});

it("offers the current active category when starting a discussion", async () => {
  const defaults = fake.rpc.getMockImplementation()!;
  const category = { id: "active", label_de: "Kursideen", archived: false };
  fake.rpc.mockImplementation(async (name) =>
    name === "knowledge_categories"
      ? {
          data: [{ ...category, id: "first", label_de: "Allgemein" }, category],
          error: null,
        }
      : defaults(name),
  );
  const client = view(null, category.id);
  await userEvent.click(
    await screen.findByRole("button", { name: "Diskussion starten" }),
  );
  const composer = screen.getByRole("heading", { name: "Diskussion starten" });
  const form = composer.closest("form");
  expect(form).not.toBeNull();
  expect(
    within(form!).getByRole("combobox", { name: "Kategorie" }),
  ).toHaveValue(category.id);
  client.clear();
});

it.each(["missing", "denied", "invalid"])(
  "shows a neutral 404 for a %s discussion without requesting posts",
  async (unavailable) => {
    fake.threadAccess = unavailable;
    const client = view(unavailable === "invalid" ? "invalid" : thread.id);
    expect(
      await screen.findByRole("heading", {
        name: "Diese Seite wurde nicht gefunden.",
      }),
    ).toBeVisible();
    expect(fake.rpc.mock.calls.some(([name]) => name === "forum_posts")).toBe(
      false,
    );
    expect(screen.queryByText(thread.title)).not.toBeInTheDocument();
    client.clear();
  },
);

it("copies only freshly authorized literal text as a blockquote and retains the existing draft", async () => {
  const client = view(),
    user = userEvent.setup();
  const editor = await screen.findByRole("textbox", {
    name: "Antwort schreiben",
  });
  fireEvent.change(editor, { target: { value: "Own draft survives" } });
  await user.click(screen.getByRole("button", { name: "Beitrag zitieren" }));
  const updated = await screen.findByRole("textbox", {
    name: "Antwort schreiben",
  });
  expect(fake.from).toHaveBeenCalledWith("forum_posts");
  expect(fake.select).toHaveBeenCalledWith("content");
  expect(fake.eq).toHaveBeenCalledWith("thread_id", thread.id);
  expect(fake.eq).toHaveBeenCalledWith("id", post.id);
  expect(fake.is).toHaveBeenCalledWith("deleted_at", null);
  expect(
    fake.rpc.mock.calls.filter(([name]) => name === "forum_posts"),
  ).toHaveLength(1);
  expect((updated as HTMLTextAreaElement).value).toContain(
    "Own draft survives",
  );
  expect((updated as HTMLTextAreaElement).value).toContain(
    "Current literal <script>",
  );
  expect(document.querySelector("script")).toBeNull();
  await user.click(
    screen.getByRole("button", { name: "Antwort veröffentlichen" }),
  );
  const call = fake.rpc.mock.calls.find(([name]) => name === "add_forum_post");
  expect(call?.[1].p_content).toMatchObject({
    type: "doc",
    content: [
      {
        type: "paragraph",
        content: [{ type: "text", text: "Own draft survives" }],
      },
      {
        type: "blockquote",
        content: [
          {
            type: "paragraph",
            content: [
              {
                type: "text",
                text: "Current literal <script>alert(1)</script> javascript:alert(2)",
              },
            ],
          },
        ],
      },
      { type: "paragraph" },
    ],
  });
  client.clear();
});
it.each(["deleted", "revoked"])(
  "refuses a now-%s source and preserves the unsent draft",
  async (status) => {
    const client = view(),
      user = userEvent.setup();
    const editor = await screen.findByRole("textbox", {
      name: "Antwort schreiben",
    });
    fireEvent.change(editor, { target: { value: "Keep my draft" } });
    fake.current = status;
    await user.click(screen.getByRole("button", { name: "Beitrag zitieren" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "nicht mehr verfügbar",
    );
    expect(
      screen.getByRole("textbox", { name: "Antwort schreiben" }),
    ).toHaveValue("Keep my draft");
    expect(
      fake.rpc.mock.calls.filter(([name]) => name === "add_forum_post"),
    ).toHaveLength(0);
    client.clear();
  },
);
it("does not offer quoting for a deleted post", async () => {
  fake.initialDeleted = true;
  const client = view();
  await screen.findByText("Dieser Beitrag wurde gelöscht.");
  expect(
    screen.queryByRole("button", { name: "Beitrag zitieren" }),
  ).not.toBeInTheDocument();
  client.clear();
});

it.each([
  {
    open: "Beitrag melden",
    title: "Beitrag melden",
    send: "Meldung senden",
    rpc: "report_forum_post",
  },
  {
    open: "Beitrag löschen",
    title: "Beitrag löschen?",
    send: "Beitrag löschen",
    rpc: "delete_forum_post",
  },
])(
  "keeps $title open while the server confirms the action",
  async ({ open, title, send, rpc }) => {
    fake.canModerate = true;
    const prior = fake.rpc.getMockImplementation()!;
    let resolve!: (result: { data: boolean; error: null }) => void;
    const pending = new Promise((finish) => {
      resolve = finish;
    });
    fake.rpc.mockImplementation((name, args) =>
      name === rpc ? pending : prior(name, args),
    );
    const client = view();
    const user = userEvent.setup();
    try {
      await user.click(await screen.findByRole("button", { name: open }));
      const dialog = await screen.findByRole("dialog", { name: title });
      const reason = within(dialog).queryByLabelText("Grund der Meldung");
      if (reason) await user.type(reason, "Fiktiver Grund für die Moderation");
      const submit = within(dialog).getByRole("button", { name: send });
      await user.click(submit);
      await user.keyboard("{Escape}");
      expect(dialog).toBeVisible();
      expect(
        within(dialog).getByRole("button", { name: "Schließen" }),
      ).toBeDisabled();
      if (reason) fireEvent.submit(reason.closest("form")!);
      expect(fake.rpc.mock.calls.filter(([name]) => name === rpc)).toHaveLength(
        1,
      );
      await act(async () => resolve({ data: true, error: null }));
      expect(screen.queryByRole("dialog", { name: title })).toBeNull();
    } finally {
      client.clear();
    }
  },
);
