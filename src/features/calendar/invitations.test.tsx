import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  cleanup,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import {
  createMemoryRouter,
  MemoryRouter,
  RouterProvider,
} from "react-router-dom";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import {
  CalendarInvitationEditor,
  CalendarInvitationOverview,
} from "./invitations";
import { invitationRecipientsQuery } from "./invitations-api";
import type { GlobalEvent } from "./publications-schema";

const mock = vi.hoisted(() => ({ rpc: vi.fn() }));

vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc: mock.rpc }) }));

const event: GlobalEvent = {
  id: "4d9f8ba3-58e2-402f-8ef6-dae10e49fa89",
  version: 4,
  title: "Fictional course opening",
  description: "",
  link_url: "",
  starts_at: "2060-02-08T08:00:00Z",
  ends_at: "2060-02-08T09:00:00Z",
  time_zone: "Europe/Berlin",
  archived_at: null,
  published: true,
  updated_at: "2060-02-01T08:00:00Z",
};
const code = "LV-0123-4567-89AB-CDEF-1234";
const query = (data: unknown) => ({
  abortSignal: async () => ({ data, error: null }),
});

let client: QueryClient;
function setup(subject: React.ReactNode) {
  client = new QueryClient();
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={["/calendar#calendar-invitations"]}>
        {subject}
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

beforeEach(async () => {
  mock.rpc.mockReset();
  await i18n.changeLanguage("de");
});
afterEach(() => {
  cleanup();
  client?.clear();
});

const firstInvitation = {
  event_id: event.id,
  event_version: event.version,
  title: event.title,
  starts_at: event.starts_at,
  ends_at: event.ends_at,
  time_zone: event.time_zone,
  revision: 2,
  response: "pending",
};

it("reopens and focuses a different exact invitation after the panel was collapsed", async () => {
  const other = {
    ...firstInvitation,
    event_id: "6776807f-7e64-47f3-8711-26a6e444fadf",
    title: "Fictional later invitation",
  };
  mock.rpc.mockImplementation((_, args) =>
    query({
      items: args.p_event_id === other.event_id ? [other] : [firstInvitation],
      next_cursor: null,
    }),
  );
  client = new QueryClient();
  const router = createMemoryRouter(
    [{ path: "*", element: <CalendarInvitationOverview actor="actor" /> }],
    {
      initialEntries: [
        `/calendar?invitation=${firstInvitation.event_id}#calendar-invitations`,
      ],
    },
  );
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  const first = await screen.findByRole("heading", {
    name: firstInvitation.title,
  });
  await waitFor(() => expect(first).toHaveFocus());
  const disclosure = first.closest("details")!;
  disclosure.open = false;
  first.blur();
  await act(() =>
    router.navigate(
      `/calendar?invitation=${other.event_id}#calendar-invitations`,
    ),
  );
  const next = await screen.findByRole("heading", { name: other.title });
  await waitFor(() => expect(next).toHaveFocus());
  expect(disclosure).toHaveAttribute("open");
});

it("confirms a response only after submitting the exact displayed invitation revision", async () => {
  const invitation = { ...firstInvitation };
  mock.rpc.mockImplementation((name: string) => {
    if (name === "calendar_invitations")
      return query({ items: [invitation], next_cursor: null });
    invitation.response = "tentative";
    invitation.revision = 3;
    return Promise.resolve({ data: true, error: null });
  });

  setup(<CalendarInvitationOverview actor="recipient" />);
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Vorläufig zusagen" }),
  );
  expect(await screen.findByText("Antwort gespeichert.")).toBeVisible();
  expect(
    screen.getByRole("button", { name: "Vorläufig zusagen" }),
  ).toBeDisabled();
  expect(mock.rpc).toHaveBeenCalledWith("reply_calendar_invitation", {
    p_event_id: event.id,
    p_event_version: 4,
    p_expected_revision: 2,
    p_response: "tentative",
  });
});

it("keeps loaded invitations and retries only the failed page on a temporary error", async () => {
  const first = firstInvitation;
  const second = {
    ...first,
    event_id: "89414ef2-d764-4472-b75e-e35903ba9248",
    title: "Fictional follow-up",
  };
  const cursor = { at: first.starts_at, id: first.event_id };
  let failed = false;
  mock.rpc.mockImplementation(
    (_name: string, args: { p_after_id?: string }) => {
      if (!args.p_after_id)
        return query({ items: [first], next_cursor: cursor });
      if (failed) return query({ items: [second], next_cursor: null });
      failed = true;
      return {
        abortSignal: async () => ({
          data: null,
          error: { message: "Gateway unavailable" },
          status: 503,
        }),
      };
    },
  );

  setup(<CalendarInvitationOverview actor="recipient" />);
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Weitere Einladungen laden" }),
  );
  const retry = await screen.findByRole("button", {
    name: "Weitere Ergebnisse erneut laden",
  });
  expect(screen.getByRole("heading", { name: first.title })).toBeVisible();
  expect(
    screen.getByRole("button", { name: "Vorläufig zusagen" }),
  ).toBeEnabled();
  await user.click(retry);
  expect(
    await screen.findByRole("heading", { name: second.title }),
  ).toBeVisible();
  expect(mock.rpc.mock.calls).toEqual([
    ["calendar_invitations", {}],
    ["calendar_invitations", { p_after_at: cursor.at, p_after_id: cursor.id }],
    ["calendar_invitations", { p_after_at: cursor.at, p_after_id: cursor.id }],
  ]);
});

it("does not retain an invitation page after an access denial", async () => {
  const first = firstInvitation;
  mock.rpc.mockImplementation((_name: string, args: { p_after_id?: string }) =>
    args.p_after_id
      ? {
          abortSignal: async () => ({
            data: null,
            error: { code: "42501" },
            status: 403,
          }),
        }
      : query({
          items: [first],
          next_cursor: { at: first.starts_at, id: first.event_id },
        }),
  );

  setup(<CalendarInvitationOverview actor="recipient" />);
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Weitere Einladungen laden" }),
  );
  expect(
    await screen.findByRole("button", { name: "Erneut versuchen" }),
  ).toBeVisible();
  expect(
    screen.queryByRole("heading", { name: first.title }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "Weitere Ergebnisse erneut laden" }),
  ).not.toBeInTheDocument();
});

it("uses the public account code to invite and the server revision to withdraw", async () => {
  let revision = 0;
  mock.rpc.mockImplementation((name: string) => {
    if (name === "calendar_invitations")
      return query(
        revision === 0
          ? []
          : [
              {
                user_code: code,
                name: "Fictional lecturer",
                revision,
                response: "pending",
                withdrawn: revision === 2,
              },
            ],
      );
    revision += 1;
    return Promise.resolve({ data: true, error: null });
  });

  await i18n.changeLanguage("en");
  setup(
    <CalendarInvitationEditor
      actor="manager"
      event={event}
      onClose={() => {}}
    />,
  );
  const user = userEvent.setup();
  const editor = screen.getByRole("dialog");
  const field = await within(editor).findByLabelText(
    "Recipient’s Luminovia ID",
  );
  await user.type(field, code.toLowerCase());
  await user.click(within(editor).getByRole("button", { name: "Invite" }));
  expect(await within(editor).findByText("Fictional lecturer")).toBeVisible();
  await user.click(
    within(editor).getByRole("button", { name: "Withdraw invitation" }),
  );
  expect(await within(editor).findByText("Withdrawn")).toBeVisible();
  expect(mock.rpc).toHaveBeenNthCalledWith(2, "set_calendar_invitation", {
    p_event_id: event.id,
    p_event_version: 4,
    p_user_code: code,
    p_expected_revision: 0,
    p_invited: true,
  });
  expect(mock.rpc).toHaveBeenCalledWith("set_calendar_invitation", {
    p_event_id: event.id,
    p_event_version: 4,
    p_user_code: code,
    p_expected_revision: 1,
    p_invited: false,
  });
});

it("hides retained candidates and roster contacts when the recipient search is denied", async () => {
  const candidate = {
    user_code: code,
    name: "Fictional candidate",
    revision: 0,
  };
  const rosterEntry = {
    user_code: "LV-0123-4567-89AB-CDEF-5678",
    name: "Fictional roster attendee",
    revision: 1,
    response: "pending",
    withdrawn: false,
  };
  let permitted = true;
  mock.rpc.mockImplementation((name: string) => {
    if (name === "calendar_invitations") return query([rosterEntry]);
    if (permitted) return query([candidate]);
    return {
      abortSignal: async () => ({ data: null, error: { code: "42501" } }),
    };
  });

  setup(
    <CalendarInvitationEditor
      actor="manager"
      event={event}
      onClose={() => {}}
    />,
  );
  const user = userEvent.setup();
  const editor = within(screen.getByRole("dialog"));
  const search = await editor.findByLabelText("Person nach Namen suchen");
  await user.type(search, "Fictional");
  await user.click(editor.getByRole("button", { name: "Suchen" }));
  expect(await editor.findByText(candidate.name)).toBeVisible();
  expect(editor.getByText(rosterEntry.name)).toBeVisible();

  permitted = false;
  await act(async () => {
    await client.invalidateQueries({
      queryKey: invitationRecipientsQuery(
        "manager",
        event.id,
        event.version,
        "Fictional",
      ).queryKey,
      exact: true,
    });
  });
  expect(await editor.findByRole("alert")).toBeVisible();
  expect(editor.queryByText(candidate.name)).not.toBeInTheDocument();
  expect(editor.queryByText(code)).not.toBeInTheDocument();
  expect(editor.queryByText(rosterEntry.name)).not.toBeInTheDocument();
  expect(
    editor.queryByRole("button", { name: "Einladen" }),
  ).not.toBeInTheDocument();

  permitted = true;
  await user.click(editor.getByRole("button", { name: "Erneut versuchen" }));
  expect(await editor.findByText(candidate.name)).toBeVisible();
  expect(editor.getByText(rosterEntry.name)).toBeVisible();
});

it("locks and retains a separate typed recipient while sending a searched invitation", async () => {
  let finish = () => {};
  mock.rpc.mockImplementation((name: string) => {
    if (name === "calendar_invitations") return query([]);
    if (name === "calendar_invitation_recipients")
      return query([
        { user_code: code, name: "Fictional candidate", revision: 0 },
      ]);
    return new Promise((resolve) => {
      finish = () => resolve({ data: true, error: null });
    });
  });
  setup(
    <CalendarInvitationEditor
      actor="manager"
      event={event}
      onClose={() => {}}
    />,
  );
  const user = userEvent.setup();
  const editor = within(screen.getByRole("dialog"));
  const field = await editor.findByLabelText(
    "Luminovia-ID der eingeladenen Person",
  );
  const manual = "LV-0123-4567-89AB-CDEF-5678";
  await user.type(field, manual);
  await user.type(
    editor.getByLabelText("Person nach Namen suchen"),
    "Fictional",
  );
  await user.click(editor.getByRole("button", { name: "Suchen" }));
  await user.click(
    await editor.findByRole("button", { name: "Fictional candidate einladen" }),
  );
  await waitFor(() =>
    expect(mock.rpc).toHaveBeenCalledWith(
      "set_calendar_invitation",
      expect.objectContaining({ p_user_code: code, p_invited: true }),
    ),
  );
  expect(field).toBeDisabled();
  expect(editor.getByRole("button", { name: "Schließen" })).toBeDisabled();

  finish();
  expect(
    await editor.findByText("Einladung im Portal erstellt."),
  ).toBeVisible();
  expect(field).toBeEnabled();
  expect(field).toHaveValue(manual);
});
