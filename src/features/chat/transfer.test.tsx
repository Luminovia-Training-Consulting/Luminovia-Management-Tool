/** Verify the room transfer controls and their explicit preview/apply boundary. */
import { act, cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { Session } from "@supabase/supabase-js";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { ChatTransfer } from "./transfer";

const { rpc, save, header, auth } = vi.hoisted(() => ({
  rpc: vi.fn(),
  save: vi.fn(),
  header: vi.fn(),
  auth: { native: null as Session | null, visible: null as Session | null },
}));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: auth.visible }),
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    auth: {
      getSession: async () => ({ data: { session: auth.native }, error: null }),
    },
    rpc: (name: string, args: unknown) => ({
      setHeader: (column: string, value: string) => {
        header(column, value);
        return { abortSignal: () => rpc(name, args) };
      },
    }),
  }),
}));
vi.mock("../../lib/blob-download", () => ({ saveBlob: save }));

/** Fake native JWT identity and assurance claims for the actual session-check helper. */
function session(user: string, id: string, revision = "initial"): Session {
  return {
    user: {
      id: user,
      aud: "authenticated",
      app_metadata: {},
      user_metadata: {},
      created_at: "",
    },
    access_token: `fixture.${btoa(JSON.stringify({ session_id: id, aal: "aal1" }))}.${revision}`,
    refresh_token: revision,
    expires_in: 3600,
    token_type: "bearer",
  };
}
const initiating = session("actor-a", "010972bd-88e7-401b-95bf-16bdacca37b7");
const otherSessionId = "a0c272fc-4707-4ee0-bc6d-c46b169aa388";
beforeEach(() => {
  auth.native = initiating;
  auth.visible = initiating;
});

afterEach(() => {
  cleanup();
  vi.resetAllMocks();
});

const timestamp = "2026-12-09T10:00:00+00:00";
const cursor = "2382a12e-82db-4eef-8b5a-1dcc78392947";
const document = {
  format: "luminovia.chat.message-drafts",
  version: 1,
  messages: [{ body: "Fiktiver Entwurf" }],
};

/** Supply the File.text API that the actual browser exposes. */
function draftFile() {
  const file = new File([JSON.stringify(document)], "entwurf.json", {
    type: "application/json",
  });
  Object.defineProperty(file, "text", {
    value: async () => JSON.stringify(document),
  });
  return file;
}

/** A successful response contains only the permitted transcript projection. */
function transcript(hasOlder: boolean) {
  return {
    format: "luminovia.chat.history",
    version: 1,
    room: { kind: "dm", title: "Beispielkontakt" },
    exported_at: timestamp,
    has_older_messages: hasOlder,
    next_before_at: hasOlder ? timestamp : null,
    next_before_id: hasOlder ? cursor : null,
    messages: [],
  };
}

it("downloads newly authorised pages and only transmits continuation after an explicit click", async () => {
  const user = userEvent.setup();
  rpc.mockResolvedValueOnce({ data: transcript(true), error: null });
  rpc.mockResolvedValueOnce({ data: transcript(false), error: null });
  render(<ChatTransfer actor="actor-a" roomId="current-room" />);
  await user.click(screen.getByRole("button", { name: "Chat-Export" }));
  expect(rpc).not.toHaveBeenCalled();
  expect(
    screen.queryByText("Nachrichtenentwürfe importieren"),
  ).not.toBeInTheDocument();
  await user.click(
    screen.getByRole("button", { name: "Verlauf herunterladen" }),
  );
  await user.click(
    await screen.findByRole("button", {
      name: "Ältere Nachrichten herunterladen",
    }),
  );
  expect(rpc.mock.calls).toEqual([
    ["export_chat_history", { p_room_id: "current-room" }],
    [
      "export_chat_history",
      {
        p_room_id: "current-room",
        p_before_at: timestamp,
        p_before_id: cursor,
      },
    ],
  ]);
  expect(header.mock.calls).toEqual(
    Array(2).fill(["Authorization", `Bearer ${initiating.access_token}`]),
  );
  expect(save.mock.calls.map(([, title]) => title)).toEqual([
    "luminovia-chat-2026-12-09-1.json",
    "luminovia-chat-2026-12-09-2.json",
  ]);
  expect(
    screen.queryByRole("button", { name: "Ältere Nachrichten herunterladen" }),
  ).not.toBeInTheDocument();
});

it("uses the same reviewed draft and request ID on a retry and only posts after separate confirmation", async () => {
  const user = userEvent.setup();
  const updateHistory = vi.fn();
  rpc.mockImplementation(async (_name, args) => ({
    data: {
      format: "luminovia.chat.message-drafts.receipt",
      version: 1,
      applied: args.p_apply,
      count: 1,
    },
    error: null,
  }));
  render(
    <ChatTransfer
      actor="actor-a"
      roomId="current-room"
      canImport
      onImport={updateHistory}
    />,
  );
  await user.click(
    screen.getByRole("button", { name: "Chat-Export und -Import" }),
  );
  await user.click(
    screen.getByRole("button", { name: "Beispieldatei herunterladen" }),
  );
  expect(save).toHaveBeenLastCalledWith(
    expect.any(Blob),
    "luminovia-chat-drafts.example.json",
  );
  expect(rpc).not.toHaveBeenCalled();

  await user.upload(
    screen.getByLabelText("JSON-Datei mit Entwürfen"),
    draftFile(),
  );
  const confirm = await screen.findByRole("button", {
    name: "Nachricht jetzt senden",
  });
  expect(screen.getByText("Fiktiver Entwurf")).toBeInTheDocument();
  expect(rpc).toHaveBeenCalledTimes(1);
  const [operation, preview] = rpc.mock.calls[0];
  expect(operation).toBe("import_chat_message_drafts");
  expect(preview).toEqual({
    p_room_id: "current-room",
    p_request_id: expect.any(String),
    p_document: document,
    p_apply: false,
  });
  expect(updateHistory).not.toHaveBeenCalled();
  auth.native = session(
    initiating.user.id,
    "010972bd-88e7-401b-95bf-16bdacca37b7",
    "refreshed",
  );
  rpc.mockResolvedValueOnce({ data: null, error: { code: "NETWORK" } });
  await user.click(confirm);
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Die Aktion konnte nicht bestätigt werden",
  );
  await user.click(confirm);
  expect(
    await screen.findByText("Die Nachricht wurde gesendet."),
  ).toBeInTheDocument();
  expect(rpc.mock.calls.slice(1)).toEqual([
    [operation, { ...preview, p_apply: true }],
    [operation, { ...preview, p_apply: true }],
  ]);
  expect(updateHistory).toHaveBeenCalledTimes(1);
  expect(header.mock.calls).toEqual([
    ["Authorization", `Bearer ${initiating.access_token}`],
    ["Authorization", `Bearer ${auth.native.access_token}`],
    ["Authorization", `Bearer ${auth.native.access_token}`],
  ]);
});

it("keeps protected-room failures and an unmounted response from downloading bytes", async () => {
  const user = userEvent.setup();
  rpc.mockResolvedValueOnce({ data: null, error: { code: "PT403" } });
  let finish: (value: unknown) => void = () => undefined;
  rpc.mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        finish = resolve;
      }),
  );
  const view = render(<ChatTransfer actor="actor-a" roomId="current-room" />);
  await user.click(screen.getByRole("button", { name: "Chat-Export" }));
  const download = screen.getByRole("button", {
    name: "Verlauf herunterladen",
  });
  await user.click(download);
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "geschützten Kurschat",
  );
  await user.click(download);
  view.unmount();
  await act(async () => finish({ data: transcript(false), error: null }));
  expect(save).not.toHaveBeenCalled();
});

it("clears a reviewed draft when native Auth changes before React receives the replacement event", async () => {
  const user = userEvent.setup();
  rpc.mockResolvedValueOnce({
    data: {
      format: "luminovia.chat.message-drafts.receipt",
      version: 1,
      applied: false,
      count: 1,
    },
    error: null,
  });
  render(<ChatTransfer actor="actor-a" roomId="current-room" canImport />);
  await user.click(
    screen.getByRole("button", { name: "Chat-Export und -Import" }),
  );
  await user.upload(
    screen.getByLabelText("JSON-Datei mit Entwürfen"),
    draftFile(),
  );
  const confirm = await screen.findByRole("button", {
    name: "Nachricht jetzt senden",
  });
  auth.native = session("actor-b", otherSessionId);
  await user.click(confirm);
  expect(await screen.findByRole("alert")).toHaveTextContent("keinen Zugriff");
  expect(rpc).toHaveBeenCalledTimes(1);
  expect(header).toHaveBeenCalledTimes(1);
  expect(screen.queryByText("Fiktiver Entwurf")).not.toBeInTheDocument();
});

it("suppresses a private response when native Auth changes after dispatch but before React is notified", async () => {
  const user = userEvent.setup();
  let finish: (value: unknown) => void = () => undefined;
  rpc.mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        finish = resolve;
      }),
  );
  render(<ChatTransfer actor="actor-a" roomId="current-room" />);
  await user.click(screen.getByRole("button", { name: "Chat-Export" }));
  await user.click(
    screen.getByRole("button", { name: "Verlauf herunterladen" }),
  );
  expect(header).toHaveBeenCalledWith(
    "Authorization",
    `Bearer ${initiating.access_token}`,
  );
  auth.native = session("actor-b", otherSessionId);
  await act(async () => finish({ data: transcript(true), error: null }));
  expect(await screen.findByRole("alert")).toHaveTextContent("keinen Zugriff");
  expect(save).not.toHaveBeenCalled();
  expect(
    screen.queryByRole("button", { name: "Ältere Nachrichten herunterladen" }),
  ).not.toBeInTheDocument();
});

it("disposes an in-flight dialog when the same room and actor get a new native session", async () => {
  const user = userEvent.setup();
  let finish: (value: unknown) => void = () => undefined;
  rpc.mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        finish = resolve;
      }),
  );
  const view = render(<ChatTransfer actor="actor-a" roomId="current-room" />);
  await user.click(screen.getByRole("button", { name: "Chat-Export" }));
  await user.click(
    screen.getByRole("button", { name: "Verlauf herunterladen" }),
  );
  auth.native = session("actor-a", otherSessionId);
  auth.visible = auth.native;
  view.rerender(<ChatTransfer actor="actor-a" roomId="current-room" />);
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  await act(async () => finish({ data: transcript(true), error: null }));
  expect(save).not.toHaveBeenCalled();
});
