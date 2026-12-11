/** Verify shared forum filters with independently controlled, actor-scoped query responses. */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter, useLocation, useNavigate } from "react-router-dom";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import { ForumDirectory } from "./forum-directory";
import type { KnowledgeCategory } from "./types";

const rpc = vi.hoisted(() => vi.fn());
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    rpc: (...args: unknown[]) => {
      const response = rpc(...args);
      if (args[0] !== "forum_threads_list" || response?.abortSignal)
        return response;
      const request = Promise.resolve(response);
      return Object.assign(request, { abortSignal: () => request });
    },
  }),
}));

const forumCategory: KnowledgeCategory = {
  id: "5b09e3ca-939f-4c9a-91b1-06316495899e",
  kind: "forum",
  slug: "questions",
  label_de: "Fragen",
  label_en: "Questions",
  archived: false,
};
const missingCategory = "d9ee682a-62b1-47d9-b550-617052958787";
const date = "2026-12-03T00:00:00Z";
const reply = (data: unknown) => ({ data, error: null });
let client: QueryClient;

function HistoryControls() {
  const navigate = useNavigate();
  const { search, hash } = useLocation();
  return (
    <>
      <button onClick={() => void navigate(-1)}>Browser back</button>
      <button onClick={() => void navigate(1)}>Browser forward</button>
      <output aria-label="URL state">{search + hash}</output>
    </>
  );
}

function open(url: string) {
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[url]}>
        <HistoryControls />
        <ForumDirectory actor="forum-reader" />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

beforeEach(async () => {
  await i18n.changeLanguage("en");
  rpc.mockImplementation(
    (name: string, params?: { p_kind?: string; p_search?: string }) => {
      switch (name) {
        case "knowledge_access":
          return reply({
            can_author: true,
            can_publish_wiki: true,
            can_moderate_forum: true,
          });
        case "knowledge_categories":
          expect(params?.p_kind).toBe("forum");
          return reply([forumCategory]);
        case "forum_threads_list":
          return reply([
            {
              id: "thread",
              title: `Thread ${params?.p_search}`,
              updated_at: date,
            },
          ]);
        default:
          throw new Error(`Unexpected call: ${name}`);
      }
    },
  );
});

afterEach(() => {
  cleanup();
  client.clear();
  rpc.mockReset();
});

it("keeps the normal forum search and its history scoped to discussions", async () => {
  const user = userEvent.setup();
  open(`/chats/forum?q=first&category=${forumCategory.id}&type=article`);
  expect(await screen.findByText("Thread first")).toBeVisible();
  await user.click(screen.getByText(/^Filters/, { selector: "summary" }));
  expect(screen.getByRole("combobox", { name: "Category" })).toBeVisible();
  expect(screen.queryByRole("combobox", { name: "Post type" })).toBeNull();
  const search = screen.getByRole("searchbox", { name: "Search the forum" });
  await user.clear(search);
  await user.type(search, "second{Enter}");
  expect(await screen.findByText("Thread second")).toBeVisible();
  await user.click(screen.getByRole("button", { name: "Browser back" }));
  expect(await screen.findByText("Thread first")).toBeVisible();
  expect(search).toHaveValue("first");
  expect(rpc).not.toHaveBeenCalledWith("knowledge_categories", {
    p_kind: "wiki",
  });
  expect(rpc).not.toHaveBeenCalledWith("wiki_pages_list", expect.anything());
});

it("labels the available moderation, answer and subscription state on a discussion", async () => {
  const defaults = rpc.getMockImplementation()!;
  rpc.mockImplementation((name, params) =>
    name === "forum_threads_list"
      ? reply([
          {
            id: "thread",
            title: "A discussion worth keeping",
            category_label_en: "Questions",
            updated_at: date,
            post_count: 7,
            pinned: true,
            accepted_post_id: "answer",
            archived: true,
            locked: true,
            subscribed: true,
          },
        ])
      : defaults(name, params),
  );
  open("/chats/forum?archived=1");

  expect(
    await screen.findByRole("complementary", { name: "Discussions" }),
  ).toBeVisible();
  const entry = await screen.findByRole("button", {
    name: /A discussion worth keeping/,
  });
  expect(entry).toHaveAccessibleName(
    /A discussion worth keeping Questions · 7 posts Pinned Accepted answer Archived Locked Subscribed/,
  );
});

it("resets a no-match search without discarding the currently open thread or URL history", async () => {
  const defaults = rpc.getMockImplementation()!;
  rpc.mockImplementation((name, params) =>
    name === "forum_threads_list" && params.p_search === "no match"
      ? reply([])
      : defaults(name, params),
  );
  const user = userEvent.setup();
  open(
    `/chats/forum?thread=retained&q=no+match&category=${forumCategory.id}&archived=1#context`,
  );
  expect(
    await screen.findByText(
      "No discussions match your search or selected filters.",
    ),
  ).toBeVisible();
  expect(
    screen.getByRole("button", { name: "Clear search “no match”" }),
  ).toBeVisible();
  await user.click(screen.getByRole("button", { name: "Reset filters" }));
  expect(screen.getByLabelText("URL state")).toHaveTextContent(
    "?thread=retained#context",
  );
  const search = screen.getByRole("searchbox", { name: "Search the forum" });
  expect(search).toHaveValue("");
  await user.click(screen.getByRole("button", { name: "Browser back" }));
  expect(search).toHaveValue("no match");
  expect(
    await screen.findByRole("button", { name: "Reset filters" }),
  ).toBeVisible();
});

it("keeps bookmarked category results hidden until the correct category source resolves", async () => {
  let resolveForum!: (value: ReturnType<typeof reply>) => void;
  const pendingForum = new Promise<ReturnType<typeof reply>>((resolve) => {
    resolveForum = resolve;
  });
  const defaults = rpc.getMockImplementation()!;
  rpc.mockImplementation((name, params) =>
    name === "knowledge_categories" && params.p_kind === "forum"
      ? pendingForum
      : defaults(name, params),
  );
  open(`/chats/forum?q=filtered&category=${forumCategory.id}`);

  await waitFor(() => {
    expect(rpc).toHaveBeenCalledWith("knowledge_categories", {
      p_kind: "forum",
    });
    expect(rpc).not.toHaveBeenCalledWith("knowledge_categories", {
      p_kind: "wiki",
    });
  });
  expect(
    screen.getByText("Loading …", { selector: '[role="status"]' }),
  ).toBeVisible();
  expect(rpc).not.toHaveBeenCalledWith("forum_threads_list", expect.anything());
  expect(rpc).not.toHaveBeenCalledWith("wiki_pages_list", expect.anything());
  await act(async () => resolveForum(reply([forumCategory])));

  expect(await screen.findByText("Thread filtered")).toBeVisible();
  expect(rpc).toHaveBeenCalledWith(
    "forum_threads_list",
    expect.objectContaining({ p_category_id: forumCategory.id }),
  );
  expect(rpc).not.toHaveBeenCalledWith("wiki_pages_list", expect.anything());
});

it("offers recovery for a failed or stale category without showing results from another category", async () => {
  const defaults = rpc.getMockImplementation()!;
  let fail = true;
  rpc.mockImplementation((name, params) =>
    name === "knowledge_categories"
      ? fail
        ? { data: null, error: new Error("category read unavailable") }
        : reply([])
      : defaults(name, params),
  );
  const user = userEvent.setup();
  open(
    `/chats/forum?type=article&q=kept&category=${missingCategory}#reference`,
  );
  const retry = await screen.findByRole("button", { name: "Try again" });
  expect(rpc).not.toHaveBeenCalledWith("wiki_pages_list", expect.anything());

  fail = false;
  await user.click(retry);
  expect(
    await screen.findByText("The selected category is unavailable.", {
      selector: "p",
    }),
  ).toBeVisible();
  expect(rpc).not.toHaveBeenCalledWith("wiki_pages_list", expect.anything());

  await user.click(
    screen.getByRole("button", { name: "Clear category filter" }),
  );
  expect(await screen.findByText("Thread kept")).toBeVisible();
  expect(screen.getByLabelText("URL state")).toHaveTextContent(
    "?type=article&q=kept#reference",
  );
  expect(rpc).toHaveBeenCalledWith(
    "forum_threads_list",
    expect.objectContaining({ p_category_id: null }),
  );
});

it("restores the applied query and search field across browser history", async () => {
  const user = userEvent.setup();
  open("/chats/forum?q=first&language=de&archived=1#reference");
  expect(await screen.findByText("Thread first")).toBeVisible();
  const search = screen.getByRole("searchbox", { name: "Search the forum" });
  await user.clear(search);
  await user.type(search, "second{Enter}");
  expect(await screen.findByText("Thread second")).toBeVisible();
  expect(screen.getByLabelText("URL state")).toHaveTextContent(
    "?q=second&language=de&archived=1#reference",
  );

  await user.click(screen.getByRole("button", { name: "Browser back" }));
  expect(await screen.findByText("Thread first")).toBeVisible();
  expect(search).toHaveValue("first");
  await user.click(screen.getByRole("button", { name: "Browser forward" }));
  expect(await screen.findByText("Thread second")).toBeVisible();
  expect(search).toHaveValue("second");
});

it("aborts an obsolete forum search when a new filter is submitted", async () => {
  const defaults = rpc.getMockImplementation()!;
  let previousSignal: AbortSignal | undefined;
  let finish!: (value: ReturnType<typeof reply>) => void;
  const previous = new Promise<ReturnType<typeof reply>>((resolve) => {
    finish = resolve;
  });
  rpc.mockImplementation((name: string, params) => {
    if (name === "forum_threads_list" && params.p_search === "first")
      return Object.assign(previous, {
        abortSignal(signal: AbortSignal) {
          previousSignal = signal;
          return previous;
        },
      });
    if (name === "forum_threads_list") {
      const current = Promise.resolve(defaults(name, params));
      return Object.assign(current, { abortSignal: () => current });
    }
    return defaults(name, params);
  });
  const user = userEvent.setup();
  open("/chats/forum?q=first");
  await waitFor(() =>
    expect(rpc).toHaveBeenCalledWith(
      "forum_threads_list",
      expect.objectContaining({ p_search: "first" }),
    ),
  );
  try {
    const search = screen.getByRole("searchbox", { name: "Search the forum" });
    await user.clear(search);
    await user.type(search, "second{Enter}");
    expect(await screen.findByText("Thread second")).toBeVisible();
    expect(previousSignal?.aborted).toBe(true);
  } finally {
    await act(async () => finish(reply([])));
  }
});
