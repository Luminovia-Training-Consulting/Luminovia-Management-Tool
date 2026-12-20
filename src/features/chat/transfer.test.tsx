/** Verify the room transfer controls and their explicit preview/apply boundary. */
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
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
  await user.click(screen.getByRole("button", { name: "Entwürfe als JSON" }));
  await waitFor(() =>
    expect(save).toHaveBeenLastCalledWith(
      expect.any(Blob),
      "luminovia-chat-drafts.json",
    ),
  );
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

const archiveRoom = "1779e51f-a884-43e8-a4c1-30b1f15997d5";
const savedArchiveId = "cc7d1fc9-bcab-42f3-9551-e7d28dbce9e9";
const original = {
  id: cursor,
  sender_name: "Fiktive Dozentin",
  created_at: timestamp,
  edited_at: null,
  body: "Fiktive archivierte Nachricht",
  reply_to_id: null,
  reactions: [{ emoji: "👍", count: 2 }],
  attachment: {
    name: "beispiel.pdf",
    size_bytes: 83,
    mime_type: "application/pdf",
  },
};
const archive = {
  format: "luminovia.chat.archive",
  version: 1,
  exported_at: timestamp,
  room: { id: archiveRoom, kind: "dm", title: "Beispielkontakt" },
  messages: [original],
  proof: `chat-hmac-v1:${"c".repeat(64)}`,
};
const summary = {
  id: savedArchiveId,
  message_count: 1,
  source: "portal",
  source_exported_at: timestamp,
  imported_at: timestamp,
};

function archiveFile(contents: unknown) {
  const text = JSON.stringify(contents);
  return withFileText(
    new File([text], "beispiel.json", { type: "application/json" }),
    text,
  );
}

function withFileText(file: File, data: string) {
  Object.defineProperty(file, "text", { value: async () => data });
  return file;
}

async function openArchiveTools(
  user: ReturnType<typeof userEvent.setup>,
  roomId = archiveRoom,
) {
  const view = render(<ChatTransfer actor="actor-a" roomId={roomId} />);
  await user.click(screen.getByRole("button", { name: "Chat-Export" }));
  await user.click(screen.getByRole("button", { name: "Chatarchive" }));
  await screen.findByRole("button", { name: "Chat-Archiv herunterladen" });
  return view;
}

function blobText(blob: Blob) {
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = reject;
    reader.onload = () => resolve(String(reader.result));
    reader.readAsText(blob);
  });
}

it("reimports the exported archive without sending and can show and remove the private copy", async () => {
  const user = userEvent.setup();
  let attempts = 0;
  rpc.mockImplementation(async (name, args) => {
    if (name === "export_chat_archive") return { data: archive, error: null };
    if (name === "import_chat_archive") {
      if (args.p_apply && ++attempts === 1)
        return { data: null, error: { code: "08006" } };
      return {
        data: {
          archive_id: args.p_apply ? savedArchiveId : null,
          applied: args.p_apply,
          duplicate: false,
          message_count: 1,
          source: "portal",
          source_exported_at: timestamp,
        },
        error: null,
      };
    }
    if (name === "list_chat_archives")
      return { data: { items: [summary] }, error: null };
    if (name === "read_chat_archive")
      return {
        data: {
          archive: summary,
          messages: [{ ...original, position: 1 }],
          next_before_position: args.p_before_position === null ? 1 : null,
        },
        error: null,
      };
    if (name === "delete_chat_archive")
      return { data: { deleted: true }, error: null };
    throw new Error("unexpected_chat_write");
  });
  await openArchiveTools(user);
  await user.click(
    screen.getByRole("button", { name: "Chat-Archiv herunterladen" }),
  );
  await screen.findByText("Chat-Archiv heruntergeladen.");
  const [[blob, name]] = save.mock.calls;
  expect(name).toBe("luminovia-chat-archive-2026-12-09.json");
  const text = await blobText(blob);
  expect(JSON.parse(text)).toEqual(archive);
  const savedFile = withFileText(
    new File([blob], name, { type: "application/json" }),
    text,
  );
  await user.upload(
    screen.getByLabelText("JSON-Datei für das Chat-Archiv"),
    savedFile,
  );
  const confirm = await screen.findByRole("button", {
    name: "Privat im Archiv speichern",
  });
  const [preview] = rpc.mock.calls.filter(
    ([operation]) => operation === "import_chat_archive",
  );
  expect(preview[1]).toMatchObject({
    p_room_id: archiveRoom,
    p_archive: archive,
    p_apply: false,
  });
  await user.click(confirm);
  await screen.findByText(
    "Die Aktion konnte nicht bestätigt werden. Versuche es erneut.",
  );
  await user.click(confirm);
  await screen.findByText("Privates Archiv gespeichert.");
  expect(
    rpc.mock.calls.filter(([operation]) => operation === "import_chat_archive"),
  ).toEqual([
    preview,
    ["import_chat_archive", { ...preview[1], p_apply: true }],
    ["import_chat_archive", { ...preview[1], p_apply: true }],
  ]);
  expect(
    rpc.mock.calls.some(([operation]) => /send|draft/.test(operation)),
  ).toBe(false);
  await user.click(
    screen.getByRole("button", { name: "Meine gespeicherten Archive" }),
  );
  await user.click(
    await screen.findByRole("button", { name: /Archiv vom .+ öffnen/ }),
  );
  expect(await screen.findByText(original.body)).toBeVisible();
  expect(
    screen.getByText(`Archivierter Name: ${original.sender_name}`),
  ).toBeVisible();
  expect(screen.getByText("Anhang im Chat: beispiel.pdf")).toBeVisible();
  expect(screen.queryByRole("link", { name: /beispiel.pdf/ })).toBeNull();
  expect(
    await screen.findByRole("heading", { name: /Archiv vom/ }),
  ).toHaveFocus();
  await user.click(
    screen.getByRole("button", { name: "Ältere Archivnachrichten" }),
  );
  await screen.findByRole("button", { name: "Neueste Archivnachrichten" });
  expect(rpc).toHaveBeenLastCalledWith("read_chat_archive", {
    p_room_id: archiveRoom,
    p_archive_id: savedArchiveId,
    p_before_position: 1,
  });
  await user.click(
    screen.getByRole("button", { name: "Privates Archiv entfernen" }),
  );
  expect(
    rpc.mock.calls.some(([operation]) => operation === "delete_chat_archive"),
  ).toBe(false);
  await user.click(
    screen.getByRole("button", { name: "Gespeichertes Archiv entfernen" }),
  );
  await screen.findByText("Privates Archiv entfernt.");
  expect(screen.queryByText(original.body)).toBeNull();
  expect(rpc).toHaveBeenLastCalledWith("delete_chat_archive", {
    p_room_id: archiveRoom,
    p_archive_id: savedArchiveId,
  });
});

it("does not preview a different room's archive or a sendable draft", async () => {
  const user = userEvent.setup();
  await openArchiveTools(user);
  const input = screen.getByLabelText("JSON-Datei für das Chat-Archiv");
  await user.upload(
    input,
    archiveFile({ ...archive, room: { ...archive.room, id: cursor } }),
  );
  await screen.findByText(
    "Die Datei ist leer, ungültig oder stammt aus einem anderen Chat.",
  );
  await user.upload(input, archiveFile(document));
  await screen.findByText(
    "Die Datei ist leer, ungültig oder stammt aus einem anderen Chat.",
  );
  expect(rpc).not.toHaveBeenCalled();
});

it("previews and saves an empty signed archive, but rejects empty legacy history", async () => {
  const user = userEvent.setup();
  const empty = { ...archive, messages: [] };
  rpc.mockImplementation(async (name, args) => {
    if (name !== "import_chat_archive") throw new Error(name);
    return {
      data: {
        archive_id: args.p_apply ? savedArchiveId : null,
        applied: args.p_apply,
        duplicate: false,
        message_count: 0,
        source: "portal",
        source_exported_at: timestamp,
      },
      error: null,
    };
  });
  await openArchiveTools(user);
  const input = screen.getByLabelText("JSON-Datei für das Chat-Archiv");
  await user.upload(input, archiveFile({ ...transcript(false), messages: [] }));
  await screen.findByText(
    "Die Datei ist leer, ungültig oder stammt aus einem anderen Chat.",
  );
  expect(rpc).not.toHaveBeenCalled();
  await user.upload(input, archiveFile(empty));
  await screen.findByText("0 archivierte Nachrichten");
  await user.click(
    screen.getByRole("button", { name: "Privat im Archiv speichern" }),
  );
  await screen.findByText("Privates Archiv gespeichert.");
  const [preview, apply] = rpc.mock.calls;
  expect(preview).toEqual([
    "import_chat_archive",
    {
      p_room_id: archiveRoom,
      p_archive: empty,
      p_request_id: expect.any(String),
      p_apply: false,
    },
  ]);
  expect(apply).toEqual([
    "import_chat_archive",
    { ...preview[1], p_apply: true },
  ]);
});

it("passes a legacy history page to the server for provenance review", async () => {
  const user = userEvent.setup();
  const legacy = {
    ...transcript(false),
    messages: [
      {
        sender_name: original.sender_name,
        body: original.body,
        created_at: timestamp,
        edited_at: null,
      },
    ],
  };
  rpc.mockResolvedValue({
    data: {
      archive_id: null,
      applied: false,
      duplicate: false,
      message_count: 1,
      source: "legacy",
      source_exported_at: timestamp,
    },
    error: null,
  });
  await openArchiveTools(user);
  await user.upload(
    screen.getByLabelText("JSON-Datei für das Chat-Archiv"),
    archiveFile(legacy),
  );
  expect(await screen.findByText(/Herkunft der Datei ungeprüft/)).toBeVisible();
  expect(rpc).toHaveBeenCalledExactlyOnceWith("import_chat_archive", {
    p_room_id: archiveRoom,
    p_archive: legacy,
    p_request_id: expect.any(String),
    p_apply: false,
  });
});

it("does not release an archive download into a different authentication session", async () => {
  const user = userEvent.setup();
  rpc.mockImplementation(async () => {
    auth.native = session("actor-a", otherSessionId);
    return { data: archive, error: null };
  });
  await openArchiveTools(user);
  await user.click(
    screen.getByRole("button", { name: "Chat-Archiv herunterladen" }),
  );
  await screen.findByText(
    "Du hast für diese Aktion keinen Zugriff auf den Chat.",
  );
  expect(save).not.toHaveBeenCalled();
  expect(header).toHaveBeenCalledExactlyOnceWith(
    "Authorization",
    `Bearer ${initiating.access_token}`,
  );
});

it("can reopen an already saved file whose archived messages have since expired", async () => {
  const user = userEvent.setup();
  rpc.mockImplementation(async (_name, args) => ({
    data: {
      archive_id: savedArchiveId,
      applied: args.p_apply,
      duplicate: true,
      message_count: 0,
      source: "portal",
      source_exported_at: timestamp,
    },
    error: null,
  }));
  await openArchiveTools(user);
  await user.upload(
    screen.getByLabelText("JSON-Datei für das Chat-Archiv"),
    archiveFile(archive),
  );
  expect(await screen.findByText("0 archivierte Nachrichten")).toBeVisible();
  await user.click(
    screen.getByRole("button", { name: "Privat im Archiv speichern" }),
  );
  await screen.findByText(
    "Diese Datei ist bereits in deinem Archiv gespeichert.",
  );
  expect(rpc.mock.calls.map(([, args]) => args.p_apply)).toEqual([false, true]);
});
