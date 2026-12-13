/** Exercise the real batch confirmation flow with fictional deletion receipts. */
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import {
  act,
  cleanup,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import i18n from "../../lib/i18n";
import { deletionAccessQuery, deletionReceiptsQuery } from "./api";
import { BulkCourseDeleteAction } from "./bulk-course-deletion";

const { accountRequest, rpc } = vi.hoisted(() => ({
  accountRequest: vi.fn(),
  rpc: vi.fn(),
}));
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc }) }));
vi.mock("../accounts/api", () => ({ accountRequest }));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: "manager" } } }),
}));

const supportTicket = "0c737b90-d28d-448c-9e03-3be2224b0623";
const courses = [
  {
    id: "run-a",
    title: "Fictional first course",
    organisation_name: "Example Academy",
  },
  {
    id: "run-b",
    title: "Fictional second course",
    organisation_name: "Example Academy",
  },
  {
    id: "run-c",
    title: "Fictional third course",
    organisation_name: "Example Academy",
  },
];

const clients: QueryClient[] = [];

beforeEach(async () => {
  await i18n.changeLanguage("en");
  accountRequest.mockReset();
});

afterEach(async () => {
  cleanup();
  clients.splice(0).forEach((client) => client.clear());
  await i18n.changeLanguage("de");
});

function setup({
  allowed = true,
  blockedId,
  pendingId,
  selection = courses.slice(0, 2),
}: {
  allowed?: boolean;
  blockedId?: string;
  pendingId?: string;
  selection?: typeof courses;
} = {}) {
  accountRequest.mockImplementation(
    async (
      path: string,
      _method?: string,
      payload?: { id?: string; plan_id?: string },
    ) => {
      if (path === "deletions/access")
        return { can_admin: false, kinds: allowed ? ["course_run"] : [] };
      if (path === "deletions/operations") return { items: [] };
      if (path === "deletions/preview") {
        const target = selection.find((course) => course.id === payload?.id)!;
        const blocked = target.id === blockedId;
        return {
          plan_id: `plan-${target.id}`,
          kind: "course_run",
          id: target.id,
          label: target.title,
          counts: { "public.course_runs": 1, "public.course_sessions": 2 },
          blockers: blocked
            ? [{ kind: "public.payment_records", code: "protected", count: 1 }]
            : [],
          can_confirm: !blocked,
          ...(blocked && {
            course_reference_links: {
              support_ticket_ids: [supportTicket],
              enquiry_id: null,
            },
          }),
          expires_at: "2099-01-01T00:00:00Z",
        };
      }
      if (path === "deletions/confirm") {
        const id = payload?.plan_id?.replace("plan-", "");
        return {
          operation_id: `operation-${id}`,
          kind: "course_run",
          id,
          status: id === pendingId ? "pending" : "completed",
        };
      }
      throw new Error(`Unexpected request: ${path}`);
    },
  );
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  clients.push(client);
  const onCompleted = vi.fn();
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <BulkCourseDeleteAction
          selection={selection}
          onCompleted={onCompleted}
        />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return { client, onCompleted, user: userEvent.setup() };
}

async function review(user: ReturnType<typeof userEvent.setup>) {
  await user.click(
    await screen.findByRole("button", { name: "Delete selected" }),
  );
  return within(
    await screen.findByRole("dialog", { name: "Delete selected courses" }),
  );
}

function confirmations() {
  return accountRequest.mock.calls.filter(
    ([path]) => path === "deletions/confirm",
  );
}

async function confirm(
  user: ReturnType<typeof userEvent.setup>,
  dialog: ReturnType<typeof within>,
) {
  const submit = await dialog.findByRole("button", {
    name: "Delete selected courses",
  });
  expect(submit).toBeDisabled();
  await user.type(
    dialog.getByRole("textbox", { name: "Type DELETE to confirm" }),
    "DELETE",
  );
  expect(submit).toBeDisabled();
  await user.click(dialog.getByRole("checkbox"));
  await user.click(submit);
}

it("keeps all four preview slots available while one course is slow", async () => {
  const selection = Array.from({ length: 10 }, (_, index) => ({
    id: `run-${index}`,
    title: `Fictional course ${index}`,
    organisation_name: "Example Academy",
  }));
  const { user } = setup({ selection });
  const original = accountRequest.getMockImplementation()!;
  const started: string[] = [];
  let active = 0;
  let maximum = 0;
  const releases = new Map<string, () => void>();
  accountRequest.mockImplementation(async (path, method, payload) => {
    if (path !== "deletions/preview") return original(path, method, payload);
    started.push(payload.id);
    maximum = Math.max(maximum, ++active);
    await new Promise<void>((resolve) => releases.set(payload.id, resolve));
    active--;
    return original(path, method, payload);
  });
  const dialog = await review(user);
  await waitFor(() =>
    expect(started).toEqual(selection.slice(0, 4).map(({ id }) => id)),
  );
  await act(async () => releases.get("run-1")?.());
  await waitFor(() => expect(started).toContain("run-4"));
  expect(active).toBe(4);
  expect(maximum).toBe(4);
  expect(confirmations()).toHaveLength(0);
  for (const { id } of selection) {
    await waitFor(() => expect(started).toContain(id));
    await act(async () => releases.get(id)?.());
  }
  expect(
    (await dialog.findAllByText(/Fictional course/)).map(
      (row) => row.textContent,
    ),
  ).toEqual(selection.map(({ title }) => title));
});

it("reviews both selected courses and uses one confirmation for their existing deletion plans", async () => {
  const { onCompleted, user } = setup();
  const dialog = await review(user);
  await dialog.findByText(courses[0].title, { exact: false });
  await dialog.findByText(courses[1].title, { exact: false });
  expect(confirmations()).toHaveLength(0);

  await confirm(user, dialog);
  await waitFor(() => expect(confirmations()).toHaveLength(2));
  expect(confirmations()).toEqual(
    courses.slice(0, 2).map(({ id }) => [
      "deletions/confirm",
      "POST",
      {
        plan_id: `plan-${id}`,
        request_id: expect.any(String),
        confirmation: "DELETE",
      },
      undefined,
      expect.objectContaining({ user: { id: "manager" } }),
    ]),
  );
  expect(confirmations()[0][2].request_id).not.toBe(
    confirmations()[1][2].request_id,
  );
  await user.click(await dialog.findByText("Close", { selector: "button" }));
  expect(onCompleted).toHaveBeenCalledWith(
    courses.slice(0, 2).map(({ id }) => id),
  );
});

it("blocks the whole selection before making any deletion request when a course is protected", async () => {
  const { user } = setup({ blockedId: courses[1].id });
  const dialog = await review(user);
  const blocker = await dialog.findByText("Payments: 1");
  const repair = dialog.getByRole("link", { name: "Open support ticket" });
  expect(repair).toHaveAttribute(
    "href",
    `/admin/platform/support/${supportTicket}`,
  );
  window.addEventListener("click", (event) => event.preventDefault(), {
    once: true,
  });
  await user.keyboard("{Control>}");
  await user.click(repair);
  await user.keyboard("{/Control}");
  expect(
    screen.getByRole("dialog", { name: "Delete selected courses" }),
  ).toBeVisible();
  const impact = dialog.getByText("Planned deletion impact");
  expect(
    blocker.compareDocumentPosition(impact) & Node.DOCUMENT_POSITION_FOLLOWING,
  ).toBeTruthy();
  const submit = dialog.queryByRole("button", {
    name: "Delete selected courses",
  });
  expect(submit).toBeNull();
  await user.click(repair);
  expect(
    screen.queryByRole("dialog", { name: "Delete selected courses" }),
  ).toBeNull();
  expect(confirmations()).toHaveLength(0);
});

it("lets the operator request a fresh narrower review before any deletion", async () => {
  const { user } = setup({ blockedId: courses[1].id });
  const dialog = await review(user);
  await user.click(
    await dialog.findByRole("button", {
      name: "Review eligible courses again (1)",
    }),
  );
  await dialog.findByRole("checkbox");
  expect(dialog.queryByText(courses[1].title)).not.toBeInTheDocument();
  expect(dialog.getByRole("checkbox")).not.toBeChecked();
  expect(confirmations()).toHaveLength(0);
  await confirm(user, dialog);
  await waitFor(() => expect(confirmations()).toHaveLength(1));
  expect(confirmations()[0][2].plan_id).toBe(`plan-${courses[0].id}`);
});

it("keeps pending receipts and completes only the courses confirmed before a stop", async () => {
  const { client, onCompleted, user } = setup({
    pendingId: courses[1].id,
    selection: courses,
  });
  const dialog = await review(user);
  await confirm(user, dialog);
  await waitFor(() =>
    expect(
      client.getQueryData(deletionReceiptsQuery("manager").queryKey),
    ).toEqual([
      expect.objectContaining({ id: courses[0].id, status: "completed" }),
      expect.objectContaining({ id: courses[1].id, status: "pending" }),
    ]),
  );
  await user.click(await dialog.findByText("Close", { selector: "button" }));
  expect(onCompleted).toHaveBeenCalledWith([courses[0].id]);
  expect(confirmations()).toHaveLength(2);
});

it("offers no delete action without the course-run capability", async () => {
  const { client } = setup({ allowed: false });
  await waitFor(() =>
    expect(
      client.getQueryData(deletionAccessQuery("manager").queryKey),
    ).toEqual({
      can_admin: false,
      kinds: [],
    }),
  );
  expect(screen.queryByRole("button", { name: "Delete selected" })).toBeNull();
  expect(confirmations()).toHaveLength(0);
});

it("keeps the page interactive during the five checks and confirmed deletion of 50 courses", async () => {
  const selection = Array.from({ length: 50 }, (_, i) => ({
    id: "run-" + i,
    title: "Course " + i,
    organisation_name: "Example",
  }));
  const { user, onCompleted } = setup({ selection });
  const original = accountRequest.getMockImplementation()!;
  rpc.mockImplementation((_name, { p_ids }: { p_ids: string[] }) => ({
    abortSignal: async () => ({
      data: await Promise.all(
        p_ids.map((id) => original("deletions/preview", "POST", { id })),
      ),
      error: null,
    }),
  }));
  let resume!: () => void;
  const wait = new Promise<void>((resolve) => {
    resume = resolve;
  });
  accountRequest.mockImplementation(async (...args) => {
    if (args[0] === "deletions/confirm") await wait;
    return original(...args);
  });
  await user.click(
    await screen.findByRole("button", { name: "Delete selected" }),
  );
  const open = await screen.findByRole("button", {
    name: "Open deletion review (50)",
  });
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(confirmations()).toHaveLength(0);
  await user.click(open);
  const dialog = within(await screen.findByRole("dialog"));
  await dialog.findByRole("checkbox");
  expect(rpc).toHaveBeenCalledTimes(5);
  expect(
    accountRequest.mock.calls.some(([path]) => path === "deletions/preview"),
  ).toBe(false);
  await confirm(user, dialog);
  expect(screen.queryByRole("dialog")).toBeNull();
  await user.click(
    await screen.findByRole("button", { name: /Deleting courses/ }),
  );
  await user.click(
    await screen.findByRole("button", { name: "Minimize and keep working" }),
  );
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(confirmations()).toHaveLength(1);
  await act(async () => resume());
  await user.click(
    await screen.findByText("Deletion report · 50 of 50 deleted"),
  );
  await user.click(await screen.findByText("Close", { selector: "button" }));
  expect(onCompleted).toHaveBeenCalledWith(selection.map((c) => c.id));
});

it("can cancel a stalled 50-course preview without a modal or a single confirmation", async () => {
  const selection = Array.from({ length: 50 }, (_, i) => ({
    id: "run-" + i,
    title: "Course " + i,
    organisation_name: "Example",
  }));
  const { user } = setup({ selection });
  const signals: AbortSignal[] = [];
  rpc.mockImplementation(() => ({
    abortSignal: (signal: AbortSignal) => {
      signals.push(signal);
      return new Promise((_, reject) =>
        signal.addEventListener("abort", () => reject(signal.reason), {
          once: true,
        }),
      );
    },
  }));
  await user.click(
    await screen.findByRole("button", { name: "Delete selected" }),
  );
  await waitFor(() => expect(signals).toHaveLength(4));
  expect(screen.queryByRole("dialog")).toBeNull();
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(signals.every((signal) => signal.aborted)).toBe(true);
  expect(screen.getByRole("button", { name: "Delete selected" })).toBeEnabled();
  expect(confirmations()).toHaveLength(0);
});
