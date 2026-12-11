/**
 * Regressions for version-bound metadata/bytes and disposal of late preview Blob URLs.
 * Controlled UI transport does not establish server file authorization.
 */
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import {
  focusManager,
  QueryClient,
  QueryClientProvider,
  useQuery,
} from "@tanstack/react-query";
import { FileUpload, SubjectDocuments } from "./files";
import type { PortalDocument } from "./api";

const state = vi.hoisted(() => ({
  exact: vi.fn(),
  readVersions: vi.fn(),
  uploadDocument: vi.fn(),
  downloadDocument: vi.fn(),
  saveDownload: vi.fn().mockResolvedValue(undefined),
}));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: "actor" } } }),
}));
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  documentQuery: (actor: string, id: string) => ({
    queryKey: ["document", actor, id],
    queryFn: state.exact,
    retry: false,
  }),
  uploadDocument: state.uploadDocument,
  downloadDocument: state.downloadDocument,
  saveDownload: state.saveDownload,
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    rpc: async () => ({ data: null, error: null }),
    from: (table: string) => {
      if (table !== "document_versions") throw new Error("Unexpected table");
      const chain = {
        select: () => chain,
        eq: () => chain,
        order: () => chain,
        abortSignal: state.readVersions,
      };
      return chain;
    },
  }),
}));
const clients: QueryClient[] = [];
beforeEach(() => {
  state.exact.mockReset().mockResolvedValue(file);
  state.readVersions.mockReset();
});
afterEach(() => {
  cleanup();
  focusManager.setFocused(undefined);
  clients.splice(0).forEach((client) => client.clear());
  vi.clearAllMocks();
  vi.unstubAllGlobals();
});
const file: PortalDocument = {
  id: "file",
  owner_id: "actor",
  uploaded_by: "actor",
  scope: "personal",
  kind: "material",
  room_id: null,
  job_id: null,
  original_name: "Fictional image.png",
  mime_type: "image/png",
  size_bytes: 120,
  status: "clean",
  current_version_id: "reviewed-version",
  created_at: "2026-01-01T00:00:00Z",
  deleted_at: null,
};

/** Render the subject with local provider/router fixtures and an isolated QueryClient. */
function setup(child: React.ReactNode) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  clients.push(client);
  client.setQueryData(["documents", "actor", "actor", "", ""], [file]);
  render(<QueryClientProvider client={client}>{child}</QueryClientProvider>);
  return client;
}

it("invalidates existing version history after a confirmed replacement instead of reopening stale rows", async () => {
  const user = userEvent.setup();
  state.uploadDocument.mockResolvedValue({
    ...file,
    current_version_id: "new-version",
  });
  const client = setup(
    <FileUpload context={{ scope: "personal", replaceId: "file" }} />,
  );
  client.setQueryData(
    ["document-versions", "file", "actor"],
    [{ id: "reviewed-version", version: 1 }],
  );
  await user.upload(
    screen.getByLabelText("Datei auswählen"),
    new File(["fictional"], "new.png", { type: "image/png" }),
  );
  await user.click(
    screen.getByRole("button", { name: "Neue Version hochladen" }),
  );
  await screen.findByText("Datei gespeichert; Format geprüft.");
  expect(
    client.getQueryState(["document-versions", "file", "actor"])?.isInvalidated,
  ).toBe(true);
});
it("clears the previous selection when a newly selected file is rejected", async () => {
  const user = userEvent.setup();
  setup(<FileUpload context={{ scope: "personal" }} />);
  const input = screen.getByLabelText("Datei auswählen");
  const upload = screen.getByRole("button", { name: "Datei hochladen" });

  await user.upload(input, new File(["x"], "valid.png", { type: "image/png" }));
  expect(upload).toBeEnabled();

  await user.upload(input, new File([], "empty.png", { type: "image/png" }));
  expect(await screen.findByRole("alert")).toBeVisible();
  expect(screen.queryByText(/valid\.png/)).not.toBeInTheDocument();
  expect(upload).toBeDisabled();
  await user.click(upload);
  expect(state.uploadDocument).not.toHaveBeenCalled();
});
it("presents the dropped file as the only pending selection and allows removing it by keyboard", async () => {
  const user = userEvent.setup();
  state.uploadDocument.mockResolvedValue(file);
  setup(<FileUpload context={{ scope: "personal" }} />);
  const input = screen.getByLabelText<HTMLInputElement>("Datei auswählen");
  const upload = screen.getByRole("button", { name: "Datei hochladen" });
  const picked = new File(["first"], "picked.txt", { type: "text/plain" });
  const dropped = new File(["second"], "dropped.txt", { type: "text/plain" });

  await user.upload(input, picked);
  expect(screen.getByRole("status")).toHaveTextContent(picked.name);
  fireEvent.drop(
    screen.getByRole("button", { name: "Andere Datei auswählen" }),
    {
      dataTransfer: { files: [dropped] },
    },
  );
  expect(input.files).toHaveLength(0);
  expect(screen.getByRole("status")).toHaveTextContent(dropped.name);
  expect(screen.queryByText(/picked\.txt/)).not.toBeInTheDocument();

  screen.getByRole("button", { name: "Auswahl entfernen" }).focus();
  await user.keyboard("{Enter}");
  expect(screen.getByRole("button", { name: "Datei auswählen" })).toHaveFocus();
  expect(screen.getByRole("status")).toBeEmptyDOMElement();
  expect(upload).toBeDisabled();
  expect(state.uploadDocument).not.toHaveBeenCalled();

  await user.upload(input, picked);
  await user.click(upload);
  await screen.findByText("Datei gespeichert; Format geprüft.");
  expect(state.uploadDocument).toHaveBeenCalledWith(
    picked,
    expect.objectContaining({ scope: "personal" }),
    expect.any(Function),
  );
});
it("refreshes a file list whose first read predates a confirmed upload", async () => {
  const user = userEvent.setup();
  let release!: (files: PortalDocument[]) => void;
  const stale = new Promise<PortalDocument[]>((resolve) => {
    release = resolve;
  });
  let calls = 0;
  let initialSignal: AbortSignal | undefined;
  const queryFn = ({ signal }: { signal: AbortSignal }) => {
    calls += 1;
    if (calls === 1) {
      initialSignal = signal;
      return stale;
    }
    return Promise.resolve([file]);
  };
  state.uploadDocument.mockResolvedValue(file);

  function List() {
    const query = useQuery({
      queryKey: ["documents", "actor", "discovery"],
      queryFn,
    });
    return (
      <div>
        {query.data?.map((item) => (
          <span key={item.id}>{item.original_name}</span>
        ))}
      </div>
    );
  }

  setup(
    <>
      <List />
      <FileUpload context={{ scope: "personal" }} />
    </>,
  );
  await waitFor(() => expect(calls).toBe(1));
  await user.upload(
    screen.getByLabelText("Datei auswählen"),
    new File(["x"], "new.png", { type: "image/png" }),
  );
  await user.click(screen.getByRole("button", { name: "Datei hochladen" }));
  await waitFor(() => expect(state.uploadDocument).toHaveBeenCalled());
  release([]);
  await waitFor(() => expect(initialSignal?.aborted).toBe(true));
  await screen.findByText(file.original_name);
  expect(calls).toBeGreaterThanOrEqual(2);
});
it("pins previews and current-row downloads to the exact selected metadata version", async () => {
  const user = userEvent.setup();
  state.downloadDocument.mockResolvedValue(
    new Blob(["fictional image"], { type: "image/png" }),
  );
  const revoke = vi.fn();

  class PreviewURL extends URL {
    static createObjectURL = vi.fn(() => "blob:fictional-preview");
    static revokeObjectURL = revoke;
  }

  vi.stubGlobal("URL", PreviewURL);
  setup(<SubjectDocuments ownerId="actor" />);
  await user.click(
    screen.getByRole("button", { name: "Herunterladen: Fictional image.png" }),
  );
  expect(state.saveDownload).toHaveBeenCalledWith(
    "file",
    "Fictional image.png",
    "reviewed-version",
  );
  await user.click(
    screen.getByRole("button", { name: "Vorschau: Fictional image.png" }),
  );
  await screen.findByRole("img", { name: "Fictional image.png" });
  expect(state.downloadDocument).toHaveBeenCalledWith(
    "file",
    "reviewed-version",
    expect.any(AbortSignal),
  );
  cleanup();
  await waitFor(() =>
    expect(revoke).toHaveBeenCalledWith("blob:fictional-preview"),
  );
});

it("retries a transient preview failure in the open dialog with the same file version", async () => {
  const user = userEvent.setup();
  state.downloadDocument
    .mockRejectedValueOnce(new Error("download_unavailable"))
    .mockResolvedValueOnce(
      new Blob(["fictional image"], { type: "image/png" }),
    );
  class PreviewURL extends URL {
    static createObjectURL = vi.fn(() => "blob:retried-preview");
    static revokeObjectURL = vi.fn();
  }
  vi.stubGlobal("URL", PreviewURL);
  setup(<SubjectDocuments ownerId="actor" />);
  await user.click(
    screen.getByRole("button", {
      name: "Vorschau: Fictional image.png",
    }),
  );
  const retry = await screen.findByRole("button", { name: "Erneut versuchen" });
  expect(PreviewURL.createObjectURL).not.toHaveBeenCalled();
  await user.click(retry);
  expect(
    await screen.findByRole("img", { name: "Fictional image.png" }),
  ).toHaveAttribute("src", "blob:retried-preview");
  expect(
    state.downloadDocument.mock.calls.map(([id, version]) => [id, version]),
  ).toEqual([
    ["file", "reviewed-version"],
    ["file", "reviewed-version"],
  ]);
});

it("aborts a preview when closed and ignores a late response without creating a Blob URL", async () => {
  const user = userEvent.setup();
  let complete!: (blob: Blob) => void;
  let signal: AbortSignal | undefined;
  state.downloadDocument.mockImplementation((_id, _version, requestSignal) => {
    signal = requestSignal;
    return new Promise<Blob>((resolve) => {
      complete = resolve;
    });
  });
  const create = vi.fn(() => "blob:late-preview");
  class PreviewURL extends URL {
    static createObjectURL = create;
    static revokeObjectURL = vi.fn();
  }
  vi.stubGlobal("URL", PreviewURL);

  setup(<SubjectDocuments ownerId="actor" />);
  await user.click(
    screen.getByRole("button", { name: "Vorschau: Fictional image.png" }),
  );
  await waitFor(() => expect(state.downloadDocument).toHaveBeenCalled());
  await user.click(screen.getByRole("button", { name: "Schließen" }));

  expect(signal?.aborted).toBe(true);
  complete(new Blob(["late bytes"]));
  await waitFor(() => expect(create).not.toHaveBeenCalled());
});

it("disposes preview bytes during access revalidation and reopens the exact version after a grant", async () => {
  const user = userEvent.setup();
  let grant!: (value: PortalDocument | null) => void;
  let recheck!: (value: PortalDocument | null) => void;
  let deny!: (value: PortalDocument | null) => void;
  state.exact
    .mockReturnValueOnce(
      new Promise((resolve) => {
        grant = resolve;
      }),
    )
    .mockReturnValueOnce(
      new Promise((resolve) => {
        recheck = resolve;
      }),
    )
    .mockReturnValueOnce(
      new Promise((resolve) => {
        deny = resolve;
      }),
    );
  state.downloadDocument.mockResolvedValue(
    new Blob(["fictional image"], { type: "image/png" }),
  );

  class PreviewURL extends URL {
    static createObjectURL = vi
      .fn()
      .mockReturnValueOnce("blob:checked-preview")
      .mockReturnValueOnce("blob:reopened-preview");
    static revokeObjectURL = vi.fn();
  }

  vi.stubGlobal("URL", PreviewURL);
  setup(<SubjectDocuments ownerId="actor" />);
  await user.click(
    screen.getByRole("button", { name: "Vorschau: Fictional image.png" }),
  );
  await waitFor(() => expect(state.exact).toHaveBeenCalledTimes(1));
  expect(state.downloadDocument).not.toHaveBeenCalled();

  await act(async () => grant(file));
  await screen.findByRole("img", { name: file.original_name });
  await act(async () => {
    focusManager.setFocused(false);
    focusManager.setFocused(true);
  });
  await waitFor(() => expect(state.exact).toHaveBeenCalledTimes(2));
  expect(
    screen.queryByRole("img", { name: file.original_name }),
  ).not.toBeInTheDocument();
  expect(PreviewURL.revokeObjectURL).toHaveBeenCalledWith(
    "blob:checked-preview",
  );
  expect(state.downloadDocument.mock.calls[0][2]).toMatchObject({
    aborted: true,
  });
  expect(state.downloadDocument).toHaveBeenCalledTimes(1);
  await act(async () => recheck(file));
  expect(
    await screen.findByRole("img", { name: file.original_name }),
  ).toHaveAttribute("src", "blob:reopened-preview");
  expect(state.downloadDocument).toHaveBeenNthCalledWith(
    2,
    file.id,
    file.current_version_id,
    expect.any(AbortSignal),
  );

  await act(async () => {
    focusManager.setFocused(false);
    focusManager.setFocused(true);
  });
  await waitFor(() => expect(state.exact).toHaveBeenCalledTimes(3));
  expect(
    screen.queryByRole("img", { name: file.original_name }),
  ).not.toBeInTheDocument();
  expect(PreviewURL.revokeObjectURL).toHaveBeenCalledWith(
    "blob:reopened-preview",
  );

  await act(async () => deny(null));
  await waitFor(() =>
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
  );
  expect(PreviewURL.revokeObjectURL).toHaveBeenCalledTimes(2);
  expect(state.downloadDocument).toHaveBeenCalledTimes(2);
});

it("does not request or render version history if the current file check is denied", async () => {
  let check!: (value: PortalDocument | null) => void;
  state.exact.mockReturnValue(
    new Promise((resolve) => {
      check = resolve;
    }),
  );
  state.readVersions.mockResolvedValue({ data: [], error: null });
  setup(<SubjectDocuments ownerId="actor" />);

  await userEvent
    .setup()
    .click(
      screen.getByRole("button", { name: "Versionen: Fictional image.png" }),
    );
  await waitFor(() => expect(state.exact).toHaveBeenCalledTimes(1));
  expect(state.readVersions).not.toHaveBeenCalled();
  await act(async () => check(null));
  await waitFor(() =>
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
  );
  expect(state.readVersions).not.toHaveBeenCalled();
});
