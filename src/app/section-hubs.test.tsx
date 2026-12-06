/** Consolidated workspaces retain their current section while feature URL state changes. */
import { afterEach, expect, it, vi } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import {
  MemoryRouter,
  Route,
  Routes,
  useLocation,
  useSearchParams,
} from "react-router-dom";
import {
  CommunicationForum,
  LegacyWikiRoute,
  SectionHub,
} from "./section-hubs";
import "../lib/i18n";

const state = vi.hoisted(() => ({ roles: ["lecturer"] }));

vi.mock("../features/auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: "company" } } }),
}));
vi.mock("@tanstack/react-query", async (original) => ({
  ...(await original<typeof import("@tanstack/react-query")>()),
  useQuery: () => ({ data: state.roles }),
}));
vi.mock("../features/operations/courses", () => ({
  CoursesPage: () => <p>Course catalogue</p>,
}));
vi.mock("../features/knowledge/articles", () => ({
  KnowledgeArticles: ({
    directory,
    alternateAction,
  }: {
    directory?: React.ReactNode;
    alternateAction?: React.ReactNode;
  }) => (
    <>
      {directory}
      {alternateAction}
      <p>Article content</p>
    </>
  ),
}));
vi.mock("../features/knowledge/forum", () => ({
  ForumPage: ({ directory }: { directory?: React.ReactNode }) => (
    <>
      {directory}
      <p>Discussion content</p>
    </>
  ),
}));
vi.mock("../features/knowledge/forum-directory", () => ({
  ForumDirectory: ({ discussionsOnly }: { discussionsOnly?: boolean }) => (
    <p>{discussionsOnly ? "Discussion directory" : "Shared directory"}</p>
  ),
}));
vi.mock("../features/help/help", () => ({
  HelpCenter: ({ embedded }: { embedded?: boolean }) => {
    const [params, setParams] = useSearchParams();
    return (
      <button
        onClick={() => {
          const next = new URLSearchParams(params);
          next.set("topic", "files");
          setParams(next);
        }}
      >
        {embedded ? "Embedded help" : "Public help"}
      </button>
    );
  },
}));
afterEach(() => {
  cleanup();
  state.roles = ["lecturer"];
});
it.each(["lecturer", "client"])(
  "shows the course catalogue with no separate replacement controls for %s",
  async (role) => {
    state.roles = [role];
    render(
      <MemoryRouter>
        <SectionHub kind="courses" />
      </MemoryRouter>,
    );
    expect(await screen.findByText("Course catalogue")).toBeVisible();
    expect(
      screen.queryByText(/Vertretung für einen Kurs|Find or claim a course/),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: /Vertretungen|Replacements/ }),
    ).not.toBeInTheDocument();
  },
);
it("embeds help without losing the active assistance section on topic navigation", async () => {
  render(
    <MemoryRouter initialEntries={["/assistance?section=help"]}>
      <SectionHub kind="assistance" />
    </MemoryRouter>,
  );
  const help = await screen.findByRole("button", { name: "Embedded help" });
  const api = screen.getByRole("link", {
    name: /API & Integrationen|API & integrations/,
  });
  expect(api).toHaveAttribute("href", "/api");
  expect(screen.queryByRole("link", { name: /Swagger|OpenAPI/ })).toBeNull();
  await userEvent.click(help);
  expect(
    screen.getByRole("button", { name: "Embedded help" }),
  ).toBeInTheDocument();
  expect(screen.queryByText("Article content")).not.toBeInTheDocument();
});

function Location() {
  const { pathname, search, hash } = useLocation();
  return <output>{pathname + search + hash}</output>;
}

function renderForum(url: string) {
  render(
    <MemoryRouter initialEntries={[url]}>
      <Routes>
        <Route
          path="/chats/forum"
          element={
            <>
              <Location />
              <CommunicationForum />
            </>
          }
        />
        <Route path="/wiki" element={<LegacyWikiRoute />} />
        <Route path="/assistance" element={<Location />} />
      </Routes>
    </MemoryRouter>,
  );
}

it.each([
  ["lecturer", "/wiki?section=wiki&page=sample#revision"],
  ["client", "/chats/forum?view=articles&page=sample"],
  ["lecturer", "/chats/forum?type=articles&q=old+search"],
])(
  "redirects %s from an obsolete article link to discussions",
  async (role, url) => {
    state.roles = [role];
    renderForum(url);
    expect(await screen.findByText("/chats/forum")).toBeVisible();
    expect(await screen.findByText("Discussion content")).toBeVisible();
    expect(screen.getByText("Discussion directory")).toBeVisible();
    expect(screen.queryByText("Article content")).not.toBeInTheDocument();
    expect(screen.queryByText("Shared directory")).not.toBeInTheDocument();
  },
);

it("keeps discussion bookmarks in the discussion-only workspace", async () => {
  const url = "/chats/forum?thread=123&q=questions#post";
  renderForum(url);
  expect(await screen.findByText("Discussion content")).toBeVisible();
  expect(screen.getByText(url)).toBeVisible();
  expect(screen.getByText("Discussion directory")).toBeVisible();
  expect(screen.queryByText("Shared directory")).not.toBeInTheDocument();
});

it("keeps old discussion bookmarks entered through Wiki", async () => {
  renderForum("/wiki?section=forum&thread=123&q=questions#post");
  expect(await screen.findByText("Discussion content")).toBeVisible();
  expect(
    screen.getByText("/chats/forum?thread=123&q=questions#post"),
  ).toBeVisible();
});

it("retains old help links including their selected article", async () => {
  state.roles = ["guest"];
  renderForum("/wiki?section=help&topic=security#guidance");
  expect(
    await screen.findByText("/assistance?topic=security#guidance"),
  ).toBeVisible();
});
