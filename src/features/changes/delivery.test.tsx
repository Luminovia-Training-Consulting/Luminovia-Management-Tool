import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { csvText } from "../../lib/csv";
import { dateTime } from "../../lib/dates";
import i18n from "../../lib/i18n";
import { DeliveryPage } from "./delivery";
import type { DeliverySession } from "./delivery-schema";
import type { LessonLogItem } from "./course-lesson-log-schema";

const state = vi.hoisted(() => ({
  rpc: vi.fn(),
  download: vi.fn(),
  roles: ["lecturer"],
  online: true,
}));
vi.mock("../../lib/csv", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../lib/csv")>()),
  downloadCsv: state.download,
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    rpc: state.rpc,
    from: () => ({
      select: () => ({
        eq: () => response(state.roles.map((role) => ({ role }))),
      }),
    }),
  }),
}));
vi.mock("../../lib/online", () => ({
  useOnline: () => state.online,
  requireOnline: () => {
    if (!state.online) throw new Error("offline");
  },
}));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({
    session: { user: { id: "ed000000-0000-4000-8000-000000000002" } },
  }),
}));

const session = "ed000000-0000-4000-8000-000000000021";
const start = "2026-01-04T22:01:12+00:00";
const end = "2026-01-05T00:00:00+00:00";
const submission = {
  id: "ed000000-0000-4000-8000-000000000024",
  revision: 1,
  outcome: "completed" as const,
  actual_start: start,
  actual_end: end,
  time_zone: "Australia/Brisbane",
  created_at: end,
  notes: "Original fictional report",
  correction_reason: "",
};
const initial: DeliverySession = {
  session_id: session,
  claim_id: "ed000000-0000-4000-8000-000000000022",
  job_id: "ed000000-0000-4000-8000-000000000023",
  course_run_id: null,
  title: "Fictional delivery session",
  lecturer_name: "Fictional lecturer",
  scheduled_start: start,
  scheduled_end: end,
  time_zone: submission.time_zone,
  status: "submitted",
  version: 2,
  actual_minutes: 119,
  scheduled_minutes: 119,
  draft: null,
  submission,
  invoice_id: null,
  can_edit: false,
  can_review: true,
  can_customer_confirm: false,
  customer_confirmed: false,
};
let item: DeliverySession, client: QueryClient;

function response(data: unknown, error: unknown = null) {
  return Object.assign(Promise.resolve({ data, error }), {
    abortSignal() {
      return this;
    },
  });
}
function mount(path = `/delivery?session=${session}`) {
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[path]}>
        <DeliveryPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}
beforeEach(async () => {
  await i18n.changeLanguage("en");
  item = { ...initial };
  state.roles = ["lecturer"];
  state.online = true;
  state.download.mockReset();
  state.rpc.mockReset();
  state.rpc.mockImplementation((name: string, args?: { p_lookup?: string }) => {
    if (name === "get_my_permissions") return response([]);
    if (name === "session_directory" && args?.p_lookup === "roles")
      return response(state.roles);
    if (name === "delivery_session") return response(item);
    if (name === "delivery_history")
      return response({
        submissions: [
          { ...submission, scheduled_start: start, scheduled_end: end },
        ],
        events: [],
      });
    return response(null, { code: "42501" });
  });
});
afterEach(() => {
  cleanup();
  client?.clear();
});

const lesson: LessonLogItem = {
  session_id: session,
  course_run_id: "ed000000-0000-4000-8000-000000000033",
  title: "Fictional scheduled lesson",
  lecturer_name: "Fictional lecturer",
  scheduled_start: start,
  scheduled_end: end,
  time_zone: submission.time_zone,
  can_sign: true,
  expected_revision: 0,
  signed: null,
  history: [],
};

it("links from the default class log and signs the reviewed input against its server version", async () => {
  let current = lesson;
  state.rpc.mockImplementation((name: string, args?: { p_lookup?: string }) => {
    if (name === "get_my_permissions") return response([]);
    if (name === "session_directory" && args?.p_lookup === "roles")
      return response(state.roles);
    if (name === "course_lesson_log_list")
      return response({ items: [current], has_more: false });
    if (name === "course_lesson_log_detail") return response(current);
    if (name === "sign_course_lesson_log") {
      const signed = {
        revision: 1,
        lecturer_name: lesson.lecturer_name,
        scheduled_start: start,
        scheduled_end: end,
        time_zone: lesson.time_zone,
        topic: "File permissions",
        description: "Short demonstration and a paired exercise",
        signed_at: end,
      };
      current = { ...current, signed, expected_revision: 1 };
      return response(signed);
    }
    throw new Error(`Unexpected legacy read or write: ${name}`);
  });
  mount("/delivery");
  const user = userEvent.setup();
  expect(
    await screen.findByRole("heading", { name: "Class log" }),
  ).toBeVisible();
  await user.click(
    await screen.findByRole("link", {
      name: /Write entry.*Fictional scheduled lesson/,
    }),
  );
  expect(state.rpc).toHaveBeenCalledWith("course_lesson_log_list", {
    p_scope: "own",
    p_before_at: null,
    p_before_id: null,
    p_limit: 25,
    p_course_run_id: null,
  });
  await user.type(
    await screen.findByRole("textbox", { name: "Topic" }),
    "File permissions",
  );
  await user.type(
    screen.getByRole("textbox", { name: "What and how did you teach?" }),
    "Short demonstration and a paired exercise",
  );
  await user.click(screen.getByRole("button", { name: "Sign entry" }));
  const confirmation = await screen.findByRole("dialog", {
    name: "Sign class log entry",
  });
  expect(confirmation).toHaveTextContent(
    "Short demonstration and a paired exercise",
  );
  expect(state.rpc).not.toHaveBeenCalledWith(
    "sign_course_lesson_log",
    expect.anything(),
  );
  await user.click(screen.getByRole("button", { name: "Confirm signature" }));
  expect(
    await screen.findByText(/^Signed by Fictional lecturer on/),
  ).toBeVisible();
  expect(state.rpc).toHaveBeenCalledWith("sign_course_lesson_log", {
    p_session_id: session,
    p_expected_revision: 0,
    p_expected_start: start,
    p_expected_end: end,
    p_request_id: expect.any(String),
    p_topic: "File permissions",
    p_description: "Short demonstration and a paired exercise",
  });
});

it("shows a company's signed lesson as read-only without asking for private evidence", async () => {
  state.roles = ["client"];
  state.rpc.mockImplementation((name: string) => {
    if (name === "get_my_permissions") return response([]);
    if (name === "course_lesson_log_detail")
      return response({
        ...lesson,
        can_sign: false,
        expected_revision: null,
        signed: {
          revision: 1,
          lecturer_name: lesson.lecturer_name,
          scheduled_start: start,
          scheduled_end: end,
          time_zone: lesson.time_zone,
          topic: "Fictional signed topic",
          description: "Fictional signed lesson summary",
          signed_at: end,
        },
      });
    throw new Error(`Unexpected RPC: ${name}`);
  });
  mount(`/delivery?log=${session}`);
  expect(
    await screen.findByText("Fictional signed lesson summary"),
  ).toBeVisible();
  expect(
    screen.queryByRole("button", { name: "Write new revision" }),
  ).not.toBeInTheDocument();
  expect(state.rpc).not.toHaveBeenCalledWith(
    "delivery_history",
    expect.anything(),
  );
});

it("shows historical events in the time zone of their recorded revision", async () => {
  item = { ...item, time_zone: "Europe/Berlin" };
  const recorded = {
    ...submission,
    scheduled_start: start,
    scheduled_end: end,
  };
  const updated = {
    ...recorded,
    id: "ed000000-0000-4000-8000-000000000025",
    revision: 2,
    time_zone: item.time_zone,
  };
  const server = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation((name) =>
    name === "delivery_history"
      ? response({
          submissions: [updated, recorded],
          events: [
            {
              id: "ed000000-0000-4000-8000-000000000026",
              submission_id: recorded.id,
              action: "confirmed",
              note: "Fictional reviewed evidence",
              created_at: end,
            },
          ],
        })
      : server(name),
  );
  mount();
  const event = (
    await screen.findByText("Fictional reviewed evidence")
  ).closest("li");
  expect(event).toHaveTextContent(dateTime(end, "en", recorded.time_zone));
  expect(event).not.toHaveTextContent(dateTime(end, "en", updated.time_zone));
  expect(event?.closest(".delivery-history > li")).toHaveTextContent(
    recorded.time_zone,
  );
});

it("recovers from a session that became unavailable after the lecturer opened the list", async () => {
  state.rpc.mockImplementation((name: string, args?: { p_lookup?: string }) => {
    if (name === "get_my_permissions") return response([]);
    if (name === "session_directory" && args?.p_lookup === "roles")
      return response(state.roles);
    if (name === "delivery_sessions")
      return response({ items: [item], has_more: false });
    if (name === "delivery_session")
      return response(null, { code: "temporary_transport_error" });
    return response(null, { code: "42501" });
  });
  mount("/delivery?view=evidence");
  const user = userEvent.setup();
  const sessionLink = await screen.findByRole("link", { name: item.title });
  expect(sessionLink).toHaveAttribute("href", `/delivery?session=${session}`);
  expect(sessionLink).toHaveAccessibleDescription(
    expect.stringContaining(item.lecturer_name),
  );
  await user.click(sessionLink);
  expect(
    await screen.findByText("This delivery record is unavailable."),
  ).toBeVisible();
  expect(
    screen.queryByRole("button", { name: "Try again" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("heading", { name: item.title }),
  ).not.toBeInTheDocument();
  expect(state.rpc).toHaveBeenCalledWith("delivery_session", {
    p_session_id: session,
  });
  expect(state.rpc).toHaveBeenCalledWith("delivery_history", {
    p_session_id: session,
  });

  await user.click(
    screen.getByRole("link", { name: "Delivery evidence overview" }),
  );
  expect(await screen.findByRole("link", { name: item.title })).toBeVisible();
  expect(
    state.rpc.mock.calls.filter(([name]) => name === "delivery_session"),
  ).toHaveLength(1);
});

it("groups progress by course and local teaching day using confirmed minutes", async () => {
  const submitted = { ...item, scheduled_minutes: 60, actual_minutes: 60 };
  const courseId = "ed000000-0000-4000-8000-000000000033";
  const confirmed = {
    ...submitted,
    session_id: "ed000000-0000-4000-8000-000000000031",
    status: "confirmed",
    actual_minutes: 90,
    course_run_id: courseId,
  };
  const later = {
    ...submitted,
    session_id: "ed000000-0000-4000-8000-000000000032",
    scheduled_start: "2026-01-05T22:01:12+00:00",
    scheduled_end: "2026-01-05T23:01:12+00:00",
    course_run_id: courseId,
  };
  const other = { ...submitted, title: "Another fictional course" };
  const respond = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation((name: string, args: unknown) =>
    name === "delivery_sessions"
      ? response({ items: [confirmed, later, other], has_more: true })
      : respond(name, args),
  );
  mount("/delivery?view=evidence");

  expect(
    await screen.findByRole("progressbar", {
      name: `Confirmed teaching time for ${item.title}`,
    }),
  ).toHaveAttribute("aria-valuenow", "50");
  expect(
    screen.getByRole("progressbar", {
      name: "Confirmed teaching time on January 6, 2026",
    }),
  ).toHaveAttribute("aria-valuenow", "0");
  expect(
    screen.getAllByRole("progressbar", {
      name: "Confirmed teaching time on January 5, 2026",
    })[0],
  ).toHaveAttribute("aria-valuenow", "100");
  expect(
    screen.getByRole("progressbar", {
      name: "Confirmed teaching time for Another fictional course",
    }),
  ).toHaveAttribute("aria-valuenow", "0");
});

it("retains the selected audience and page when returning from a delivery record", async () => {
  const firstPageItem = {
    ...item,
    session_id: "ed000000-0000-4000-8000-000000000031",
    title: "Earlier page",
  };
  state.rpc.mockImplementation(
    (name: string, args?: { p_before_id?: string; p_lookup?: string }) => {
      if (name === "get_my_permissions") return response(["courses.manage"]);
      if (name === "session_directory" && args?.p_lookup === "roles")
        return response(state.roles);
      if (name === "delivery_sessions")
        return args?.p_before_id === firstPageItem.session_id
          ? response({ items: [item], has_more: false })
          : response({ items: [firstPageItem], has_more: true });
      if (name === "delivery_session") return response(item);
      if (name === "delivery_history")
        return response({ submissions: [], events: [] });
      return response(null, { code: "42501" });
    },
  );
  mount("/delivery?view=evidence");
  const user = userEvent.setup();
  const view = await screen.findByRole("combobox", { name: "View" });
  expect(view).toHaveValue("management");
  await user.selectOptions(view, "own");
  await user.click(
    await screen.findByRole("button", { name: "More sessions" }),
  );
  await user.click(await screen.findByRole("link", { name: item.title }));
  expect(
    await screen.findByRole("heading", { name: item.title }),
  ).toBeVisible();
  await user.click(
    screen.getByRole("link", { name: "Delivery evidence overview" }),
  );
  expect(await screen.findByRole("combobox", { name: "View" })).toHaveValue(
    "own",
  );
  expect(await screen.findByRole("link", { name: item.title })).toBeVisible();
  expect(screen.getByRole("button", { name: "Previous page" })).toBeVisible();
  expect(screen.queryByRole("link", { name: firstPageItem.title })).toBeNull();
});

it.each(["broken-link", ""])(
  "offers delivery overview without requesting an invalid session (%s)",
  async (id) => {
    mount(`/delivery?session=${id}`);
    expect(
      await screen.findByText("This delivery record is unavailable."),
    ).toBeVisible();
    expect(
      screen.getByRole("link", { name: "Delivery evidence overview" }),
    ).toHaveAttribute("href", "/delivery?view=evidence");
    expect(state.rpc).not.toHaveBeenCalled();
  },
);

it("preserves a retry for a temporarily unavailable delivery session", async () => {
  const respond = state.rpc.getMockImplementation()!;
  let unavailable = true;
  state.rpc.mockImplementation((name: string) => {
    if (name === "delivery_session" && unavailable)
      return response(null, { code: "temporary_transport_error" });
    return respond(name);
  });
  mount(`/delivery?session=${session.toUpperCase()}`);
  const user = userEvent.setup();
  const retry = await screen.findByRole("button", { name: "Try again" });
  expect(
    screen.getByRole("link", { name: "Delivery evidence overview" }),
  ).toBeVisible();
  unavailable = false;
  await user.click(retry);
  expect(
    await screen.findByRole("heading", { name: item.title }),
  ).toBeVisible();
  expect(state.rpc).toHaveBeenCalledWith("delivery_session", {
    p_session_id: session,
  });
});

it("opens the exact notification session and requires a reason before reopening the reviewed version", async () => {
  const user = userEvent.setup();
  state.rpc
    .mockImplementationOnce(() => response(item))
    .mockImplementationOnce(() => response({ submissions: [], events: [] }));
  mount();
  expect(
    await screen.findByRole("heading", { name: item.title }),
  ).toBeVisible();
  const reopen = screen.getByRole("button", { name: "Request a correction" });
  expect(reopen).toBeDisabled();
  await user.type(
    screen.getByRole("textbox", { name: "Review reason" }),
    "Verify the actual time",
  );
  expect(reopen).toBeEnabled();
  await user.click(reopen);
  expect(state.rpc).toHaveBeenCalledWith("review_delivery", {
    p_session_id: session,
    p_expected_version: 2,
    p_request_id: expect.any(String),
    p_action: "request_correction",
    p_note: "Verify the actual time",
  });
  expect(
    await screen.findByText(
      "The change was not saved. Check the current evidence and try again.",
    ),
  ).toBeVisible();
});

it("lets a lecturer correct a reopened submission in German and preserves unchanged exact instants", async () => {
  await i18n.changeLanguage("de");
  const user = userEvent.setup();
  item = {
    ...item,
    can_review: false,
    can_edit: true,
    status: "correction_requested",
    version: 3,
  };
  const respond = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation((name: string, args: unknown) => {
    if (name === "save_delivery_draft") {
      item = {
        ...item,
        status: "draft",
        version: 4,
        draft: {
          outcome: submission.outcome,
          actual_start: submission.actual_start,
          actual_end: submission.actual_end,
          time_zone: submission.time_zone,
          notes: submission.notes,
          correction_reason: "Zeiten verglichen",
        },
      };
      return response(item);
    }
    return respond(name, args);
  });
  mount();
  expect(
    await screen.findByRole("heading", { name: "Leistungsnachweise" }),
  ).toBeVisible();
  expect(
    await screen.findByRole("textbox", { name: "Begründung der Korrektur" }),
  ).toBeRequired();
  expect(
    screen.queryByRole("button", { name: "Korrektur anfragen" }),
  ).not.toBeInTheDocument();
  await user.type(
    screen.getByRole("textbox", { name: "Begründung der Korrektur" }),
    "Zeiten verglichen",
  );
  await user.click(screen.getByRole("button", { name: "Entwurf speichern" }));
  expect(state.rpc).toHaveBeenCalledWith(
    "save_delivery_draft",
    expect.objectContaining({
      p_session_id: session,
      p_expected_version: 3,
      p_payload: expect.objectContaining({
        actual_start: start,
        actual_end: end,
        time_zone: "Australia/Brisbane",
        correction_reason: "Zeiten verglichen",
      }),
    }),
  );
  expect(
    await screen.findByRole("button", {
      name: "Gespeicherten Nachweis einreichen",
    }),
  ).toBeEnabled();
  await user.type(
    screen.getByRole("textbox", { name: "Notizen zum Unterricht" }),
    " Änderung",
  );
  expect(
    screen.getByRole("button", { name: "Gespeicherten Nachweis einreichen" }),
  ).toBeDisabled();
  expect(screen.getByText("Original fictional report")).toBeVisible();
});

it("hides retained evidence if the server denies the exact session", async () => {
  state.rpc.mockImplementation(() => response(null, { code: "42501" }));
  mount();
  await waitFor(() => expect(screen.getByRole("alert")).toBeVisible());
  expect(screen.queryByText(initial.title)).not.toBeInTheDocument();
  expect(screen.queryByText(submission.notes)).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "Request a correction" }),
  ).not.toBeInTheDocument();
});

it("downloads a fresh authorized page with exact times, stable codes and escaped cells", async () => {
  const user = userEvent.setup();
  state.roles.push("client");
  const respond = state.rpc.getMockImplementation()!;
  const secondPageId = "ed000000-0000-4000-8000-000000000031";
  const firstPage = { ...item, status: "confirmed" };
  const secondPage = {
    ...firstPage,
    session_id: secondPageId,
    title: "Fictional older session",
  };
  const refreshed = {
    ...secondPage,
    title: '=Fictional "course", revised',
    lecturer_name: "+Fictional name",
    submission: {
      ...submission,
      revision: 2,
      correction_reason: "Confidential correction",
    },
    invoice_id: "ed000000-0000-4000-8000-000000000034",
  };
  let refresh = false;
  state.rpc.mockImplementation(
    (name: string, args: { p_before_id?: string }) => {
      if (name !== "delivery_sessions") return respond(name, args);
      if (args.p_before_id === session)
        return response({
          items: [refresh ? refreshed : secondPage],
          has_more: false,
        });
      return response({ items: [firstPage], has_more: true });
    },
  );
  mount("/delivery?view=evidence");
  await user.selectOptions(
    await screen.findByRole("combobox", { name: "View" }),
    "customer",
  );
  await user.click(
    await screen.findByRole("button", { name: "More sessions" }),
  );
  expect(
    await screen.findByRole("link", { name: secondPage.title }),
  ).toBeVisible();
  refresh = true;
  await user.click(
    screen.getByRole("button", { name: "Download this page as CSV" }),
  );
  await waitFor(() => expect(state.download).toHaveBeenCalledOnce());
  expect(state.rpc).toHaveBeenLastCalledWith("delivery_sessions", {
    p_scope: "customer",
    p_before_at: start,
    p_before_id: session,
    p_limit: 25,
  });
  const [[filename, rows]] = state.download.mock.calls;
  expect(filename).toBe("luminovia-delivery-evidence-customer.csv");
  expect(rows).toHaveLength(2);
  const csv = csvText(rows);
  expect(csv).toContain(
    `"'=Fictional ""course"", revised","'+Fictional name","${start}","${end}","Australia/Brisbane"`,
  );
  expect(csv).toContain('"119","completed","confirmed","2"');
  expect(csv).not.toContain("Fictional older session");
  expect(csv).not.toContain(firstPage.title);
  expect(csv).not.toContain("Confidential correction");
  expect(csv).not.toContain(submission.notes);
  expect(csv).not.toContain(refreshed.invoice_id);
});

it("discards the cached list if the current export read is denied", async () => {
  const user = userEvent.setup();
  const respond = state.rpc.getMockImplementation()!;
  let revoked = false;
  state.rpc.mockImplementation((name: string, args: unknown) => {
    if (name !== "delivery_sessions") return respond(name, args);
    return revoked
      ? response(null, { code: "42501" })
      : response({ items: [item], has_more: false });
  });
  mount("/delivery?view=evidence");
  const download = await screen.findByRole("button", {
    name: "Download this page as CSV",
  });
  revoked = true;
  await user.click(download);
  expect(await screen.findByRole("alert")).toBeVisible();
  expect(
    screen.queryByRole("link", { name: item.title }),
  ).not.toBeInTheDocument();
  expect(state.download).not.toHaveBeenCalled();
});

it("does not download a delayed response after switching views", async () => {
  const user = userEvent.setup();
  state.roles.push("client");
  const respond = state.rpc.getMockImplementation()!;
  let delay = false;
  let resolve!: (result: { data: unknown; error: null }) => void;
  let signal: AbortSignal | undefined;
  const pending = new Promise<{ data: unknown; error: null }>((done) => {
    resolve = done;
  });
  const page = { items: [item], has_more: false };
  state.rpc.mockImplementation((name: string, args: { p_scope?: string }) => {
    if (name !== "delivery_sessions") return respond(name, args);
    if (args.p_scope === "customer")
      return response({ items: [], has_more: false });
    if (!delay) return response(page);
    return {
      abortSignal(value: AbortSignal) {
        signal = value;
        return pending;
      },
    };
  });
  mount("/delivery?view=evidence");
  const download = await screen.findByRole("button", {
    name: "Download this page as CSV",
  });
  delay = true;
  await user.click(download);
  expect(
    await screen.findByRole("button", { name: "Refreshing the current page" }),
  ).toBeDisabled();
  await user.selectOptions(
    screen.getByRole("combobox", { name: "View" }),
    "customer",
  );
  expect(await screen.findByText("This view has no sessions.")).toBeVisible();
  expect(signal?.aborted).toBe(true);
  await act(async () => resolve({ data: page, error: null }));
  expect(state.download).not.toHaveBeenCalled();
});

it("labels the export in German and disables it while offline", async () => {
  await i18n.changeLanguage("de");
  const respond = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation((name: string, args: unknown) =>
    name === "delivery_sessions"
      ? response({ items: [item], has_more: false })
      : respond(name, args),
  );
  state.online = false;
  mount("/delivery?view=evidence");
  expect(
    await screen.findByRole("button", {
      name: "Diese Seite als CSV herunterladen",
    }),
  ).toBeDisabled();
  expect(state.download).not.toHaveBeenCalled();
});
