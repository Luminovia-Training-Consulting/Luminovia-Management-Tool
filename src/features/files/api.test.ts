/**
 * Unit tests for file transfer helpers, session boundaries, job-source checks,
 * error mapping and REST query fallbacks in ./api.ts.
 */
import { QueryClient } from "@tanstack/react-query";
import type { Session } from "@supabase/supabase-js";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  documentQuery,
  documentsQuery,
  downloadCourseArchive,
  downloadDocument,
  downloadError,
  jobSourceAvailable,
  saveExpenseReceipt,
  saveJobSource,
  uploadDocument,
  type PortalDocument,
} from "./api";
import { InvalidDocumentCursor } from "./document-cursor";
import { saveBlob } from "../../lib/blob-download";

const supabase = vi.hoisted(() => ({
  getSession: vi.fn(),
  rpc: vi.fn(),
  from: vi.fn(),
}));

vi.mock("../../lib/supabase", () => ({
  db: () => ({
    auth: { getSession: supabase.getSession },
    rpc: supabase.rpc,
    from: supabase.from,
  }),
}));

vi.mock("../../lib/blob-download", () => ({
  saveBlob: vi.fn(),
}));

class MockXHR {
  static instances: MockXHR[] = [];
  static throwOnSend = false;
  upload = {
    onprogress: null as null | ((event: ProgressEvent) => void),
    onload: null as null | (() => void),
  };
  onerror: null | (() => void) = null;
  ontimeout: null | (() => void) = null;
  onabort: null | (() => void) = null;
  abort = vi.fn(() => this.onabort?.());
  onload: null | (() => void) = null;
  responseText = "";
  status = 0;
  timeout = 0;
  form?: FormData;
  headers: Record<string, string> = {};
  open = vi.fn();

  constructor() {
    MockXHR.instances.push(this);
  }

  setRequestHeader = (name: string, value: string) => {
    this.headers[name] = value;
  };

  send = (form: FormData) => {
    if (MockXHR.throwOnSend) throw new Error("send_failed");
    this.form = form;
  };
}

function nativeToken(sessionId: string, aal: "aal1" | "aal2", rev: string) {
  const claims = btoa(JSON.stringify({ session_id: sessionId, aal }));
  return `fictional.${claims}.${rev}`;
}

function makeSession(
  userId = "actor-1",
  accessToken = "fictional-token",
): Session {
  return {
    access_token: accessToken,
    refresh_token: "refresh",
    expires_in: 3600,
    token_type: "bearer",
    user: { id: userId } as Session["user"],
  };
}

function makeDoc(overrides: Partial<PortalDocument> = {}): PortalDocument {
  return {
    id: "c88e7e38-e03a-4a14-9a15-f590786fc001",
    owner_id: "actor-1",
    uploaded_by: "actor-1",
    scope: "personal",
    kind: "material",
    room_id: null,
    job_id: null,
    original_name: "lesson.pdf",
    mime_type: "application/pdf",
    size_bytes: 128,
    status: "clean",
    current_version_id: "c88e7e38-e03a-4a14-9a15-f590786fc002",
    created_at: "2026-03-01T10:00:00Z",
    deleted_at: null,
    ...overrides,
  };
}

function rpcResponse(data: unknown, error: unknown = null) {
  const promise = Promise.resolve({ data, error });
  return Object.assign(promise, {
    setHeader: () => promise,
    abortSignal: () => promise,
  });
}

const clients: QueryClient[] = [];
function queryClient() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, retryDelay: 0, gcTime: 0 } },
  });
  clients.push(client);
  return client;
}

const sampleFile = () =>
  new File(["Fictional bytes"], "lesson.pdf", { type: "application/pdf" });

beforeEach(() => {
  MockXHR.instances = [];
  MockXHR.throwOnSend = false;
  supabase.getSession.mockReset().mockResolvedValue({
    data: { session: makeSession() },
    error: null,
  });
  supabase.rpc.mockReset();
  supabase.from.mockReset();
  vi.mocked(saveBlob).mockReset();
  Object.defineProperty(navigator, "onLine", {
    configurable: true,
    value: true,
  });
  vi.stubGlobal("XMLHttpRequest", MockXHR);
  vi.stubEnv("VITE_SUPABASE_URL", "https://fictional.example.invalid/backend");
  vi.stubEnv("VITE_SUPABASE_PUBLISHABLE_KEY", "sb_publishable_fictional");
  vi.stubEnv("PORTAL_STORAGE_ONLY", "");
});

afterEach(() => {
  clients.splice(0).forEach((client) => client.clear());
  vi.unstubAllGlobals();
  vi.unstubAllEnvs();
  vi.restoreAllMocks();
});

describe("files/api upload edge cases", () => {
  it.each([
    [
      503,
      '{"error":"scanner_unavailable","document_id":"secret"}',
      "scanner_unavailable",
    ],
    [502, "private upstream response", "upload_failed"],
    [403, '{"error":"upload_not_allowed"}', "upload_not_allowed"],
  ] as const)(
    "retains HTTP %i with a safe upload message",
    async (status, response, message) => {
      const pending = uploadDocument(sampleFile(), { scope: "personal" });
      await vi.waitFor(() => expect(MockXHR.instances).toHaveLength(1));
      const xhr = MockXHR.instances[0];
      xhr.status = status;
      xhr.responseText = response;
      xhr.onload?.();
      await expect(pending).rejects.toMatchObject({ status, message });
    },
  );
  it.each(["cv", "certificate"])(
    "keeps a delegated %s upload and existing list bound to the selected person",
    async (kind) => {
      const ownerId = "owner-1";
      const promise = uploadDocument(sampleFile(), {
        scope: "personal",
        kind,
        ownerId,
      });
      await vi.waitFor(() => expect(MockXHR.instances).toHaveLength(1));
      const xhr = MockXHR.instances[0];
      expect(xhr.form?.get("owner_id")).toBe(ownerId);
      xhr.status = 200;
      xhr.responseText = JSON.stringify({ document: makeDoc({ kind }) });
      xhr.onload?.();
      await expect(promise).rejects.toThrow("upload_failed");
      const options = documentsQuery("actor-1", ownerId, kind);
      supabase.rpc.mockReturnValue(rpcResponse([makeDoc({ kind })]));
      await expect(queryClient().fetchQuery(options)).rejects.toThrow(
        "invalid_document_page",
      );
      const owned = makeDoc({ kind, owner_id: ownerId });
      supabase.rpc.mockReturnValue(rpcResponse([owned]));
      await expect(queryClient().fetchQuery(options)).resolves.toEqual([owned]);
    },
  );

  it("sets message_only, course_chat and custom kind when requested", async () => {
    const doc = makeDoc();
    const expectedSession = makeSession();
    const promise = uploadDocument(sampleFile(), {
      scope: "room",
      kind: "custom_kind",
      messageOnly: true,
      courseChat: true,
      expectedSession,
    });
    await vi.waitFor(() => expect(MockXHR.instances).toHaveLength(1));
    const xhr = MockXHR.instances[0];
    expect(xhr.form?.get("kind")).toBe("custom_kind");
    expect(xhr.form?.get("message_only")).toBe("true");
    expect(xhr.form?.get("course_chat")).toBe("true");
    xhr.status = 200;
    xhr.responseText = JSON.stringify({ document: doc });
    xhr.onload?.();
    await expect(promise).resolves.toEqual(doc);
  });

  it("rejects uploadDocument when expectedSession differs from the active native session", async () => {
    const expected = makeSession(
      "actor-1",
      nativeToken("bf8e341c-0f96-411f-b73b-1e1c924c0100", "aal2", "a"),
    );
    supabase.getSession.mockResolvedValueOnce({
      data: {
        session: makeSession(
          "actor-1",
          nativeToken("bf8e341c-0f96-411f-b73b-1e1c924c0101", "aal2", "b"),
        ),
      },
      error: null,
    });
    await expect(
      uploadDocument(sampleFile(), {
        scope: "personal",
        expectedSession: expected,
      }),
    ).rejects.toThrow("account_changed");
    expect(MockXHR.instances).toHaveLength(0);
  });

  it("rejects upload_failed if xhr.send throws synchronously", async () => {
    MockXHR.throwOnSend = true;
    await expect(
      uploadDocument(sampleFile(), { scope: "personal" }),
    ).rejects.toThrow("upload_failed");
  });

  it("ignores progress during validation and late events after completion, and sanitizes invalid error codes", async () => {
    const onProgress = vi.fn();
    const promise = uploadDocument(
      sampleFile(),
      { scope: "personal" },
      onProgress,
    );
    await vi.waitFor(() => expect(MockXHR.instances).toHaveLength(1));
    const xhr = MockXHR.instances[0];

    xhr.upload.onload?.();
    xhr.upload.onprogress?.(
      new ProgressEvent("progress", {
        loaded: 50,
        total: 100,
        lengthComputable: true,
      }),
    );
    expect(onProgress).not.toHaveBeenCalled();

    xhr.status = 400;
    xhr.responseText = JSON.stringify({ error: "Not Valid Code!" });
    xhr.onload?.();
    await expect(promise).rejects.toThrow("upload_failed");

    // Subsequent late events after finish must be no-ops.
    xhr.upload.onload?.();
    xhr.onload?.();
  });
});

describe("files/api downloads, job sources and error mapping", () => {
  it("checks expectedSession before downloading a document", async () => {
    const expected = makeSession(
      "actor-1",
      nativeToken("bf8e341c-0f96-411f-b73b-1e1c924c0100", "aal2", "a"),
    );
    supabase.getSession.mockResolvedValueOnce({
      data: {
        session: makeSession(
          "actor-1",
          nativeToken("bf8e341c-0f96-411f-b73b-1e1c924c0101", "aal2", "b"),
        ),
      },
      error: null,
    });
    const fetchMock = vi.fn();
    vi.stubGlobal("fetch", fetchMock);
    await expect(
      downloadDocument("doc-1", "v-1", undefined, expected),
    ).rejects.toThrow("account_changed");
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it("downloads H5P course archives with the h5p-download mode", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("h5p-bytes"));
    vi.stubGlobal("fetch", fetchMock);
    const controller = new AbortController();
    const blob = await downloadCourseArchive(
      "h5p",
      "run-1",
      "v-1",
      controller.signal,
    );
    expect(await blob.text()).toBe("h5p-bytes");
    expect(fetchMock).toHaveBeenCalledWith(
      "https://fictional.example.invalid/backend/functions/v1/files?mode=h5p-download",
      expect.objectContaining({
        body: JSON.stringify({
          action: "course_h5p_download",
          run_id: "run-1",
          version_id: "v-1",
        }),
      }),
    );
  });

  it("checks jobSourceAvailable for available, denied, missing and unexpected errors", async () => {
    const signal = new AbortController().signal;
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce(new Response("ok", { status: 200 }))
      .mockResolvedValueOnce(
        new Response(JSON.stringify({ error: "access_denied" }), {
          status: 403,
        }),
      )
      .mockResolvedValueOnce(
        new Response(JSON.stringify({ error: "file_not_found" }), {
          status: 404,
        }),
      )
      .mockResolvedValueOnce(new Response("boom", { status: 500 }))
      .mockRejectedValueOnce("non-error-failure");
    vi.stubGlobal("fetch", fetchMock);

    await expect(jobSourceAvailable("job-1", "src-1", signal)).resolves.toBe(
      true,
    );
    await expect(jobSourceAvailable("job-1", "src-1", signal)).resolves.toBe(
      false,
    );
    await expect(jobSourceAvailable("job-1", "src-1", signal)).resolves.toBe(
      false,
    );
    await expect(jobSourceAvailable("job-1", "src-1", signal)).rejects.toThrow(
      "download_failed",
    );
    await expect(jobSourceAvailable("job-1", "src-1", signal)).rejects.toBe(
      "non-error-failure",
    );
  });

  it("saves job sources and expense receipts via saveBlob on success", async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce(new Response("source-bytes", { status: 200 }))
      .mockResolvedValueOnce(new Response("receipt-bytes", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await saveJobSource("job-1", "src-1", "Briefing.pdf");
    const firstCall = vi.mocked(saveBlob).mock.calls[0];
    expect(firstCall?.[1]).toBe("Briefing.pdf");
    await expect((firstCall?.[0] as Blob).text()).resolves.toBe("source-bytes");

    await saveExpenseReceipt("exp-1", "v-1", "Receipt.pdf");
    const secondCall = vi.mocked(saveBlob).mock.calls[1];
    expect(secondCall?.[1]).toBe("Receipt.pdf");
    await expect((secondCall?.[0] as Blob).text()).resolves.toBe(
      "receipt-bytes",
    );
  });

  it.each([
    [new Error("file_not_found"), "file_not_found"],
    [new Error("file_not_clean"), "file_not_clean"],
    [new Error("download_unavailable"), "download_unavailable"],
    [new Error("access_denied"), "download_access_denied"],
    [new Error("authentication_required"), "download_sign_in"],
    [new Error("account_changed"), "download_sign_in"],
    [new Error("unexpected"), "error"],
    ["not-an-error", "error"],
  ])("maps downloadError(%p) to %s", (input, expected) => {
    expect(downloadError(input)).toBe(expected);
  });
});

describe("files/api documentQuery and documentsQuery fallbacks and intervals", () => {
  it("only opens a single live document matching the requested ID", async () => {
    const file = makeDoc();
    for (const result of [
      [makeDoc({ id: "other" })],
      [file, file],
      [makeDoc({ deleted_at: file.created_at })],
    ]) {
      supabase.rpc.mockReturnValue(rpcResponse(result));
      await expect(
        queryClient().fetchQuery(documentQuery("actor-1", file.id)),
      ).rejects.toThrow("invalid_document_page");
    }
    expect(supabase.from).not.toHaveBeenCalled();
  });
  it("preserves both job visibility stages and rejects unrelated metadata", async () => {
    const options = documentsQuery("actor-1", undefined, undefined, "job-1");
    const before = makeDoc({ job_id: "job-1", scope: "job_before" });
    const after = makeDoc({ job_id: "job-1", scope: "job_after", id: "after" });
    supabase.rpc.mockReturnValue(rpcResponse([before, after]));
    await expect(queryClient().fetchQuery(options)).resolves.toEqual([
      before,
      after,
    ]);
    for (const invalid of [
      { job_id: "job-2" },
      { scope: "personal" },
      { kind: "certificate" },
      { deleted_at: after.created_at },
    ]) {
      supabase.rpc.mockReturnValue(
        rpcResponse([before, { ...after, ...invalid }]),
      );
      await expect(queryClient().fetchQuery(options)).rejects.toThrow(
        "invalid_document_page",
      );
    }
    expect(supabase.from).not.toHaveBeenCalled();
  });
  it.each(["cv", "certificate"])(
    "retains every %s after the native 250-row boundary, including microseconds",
    async (kind) => {
      const first = Array.from({ length: 250 }, (_, i) =>
        makeDoc({
          id: String(999 - i),
          kind,
          created_at: "2026-03-01T10:00:00.000002Z",
        }),
      );
      const next = makeDoc({ kind, created_at: "2026-03-01T10:00:00.000001Z" });
      const options = documentsQuery("actor-1", "actor-1", kind);
      supabase.rpc
        .mockReturnValueOnce(rpcResponse(first))
        .mockReturnValueOnce(rpcResponse([next]));
      await expect(queryClient().fetchQuery(options)).resolves.toEqual([
        ...first,
        next,
      ]);
      expect(supabase.rpc).toHaveBeenLastCalledWith(
        "document_index",
        expect.objectContaining({
          p_lookup: "page",
          owner: "actor-1",
          kind,
          before_id: "750",
          before_at: first[249].created_at,
        }),
      );
      supabase.rpc
        .mockReturnValueOnce(rpcResponse(first))
        .mockReturnValueOnce(rpcResponse([first[12], next]));
      await expect(queryClient().fetchQuery(options)).rejects.toThrow(
        InvalidDocumentCursor,
      );
    },
  );
  const missingRpc = {
    code: "PGRST202",
    message: "Could not find the function public.document_index",
  };

  it("falls back to REST in documentQuery when document_index RPC is absent", async () => {
    const doc = makeDoc();
    supabase.rpc.mockReturnValue(rpcResponse(null, missingRpc));
    const maybeSingle = vi
      .fn()
      .mockResolvedValueOnce({ data: doc, error: null })
      .mockResolvedValueOnce({ data: null, error: null })
      .mockResolvedValueOnce({ data: null, error: { code: "42501" } });
    const chain = {
      select: vi.fn().mockReturnThis(),
      eq: vi.fn().mockReturnThis(),
      abortSignal: vi.fn().mockReturnThis(),
      maybeSingle,
    };
    supabase.from.mockReturnValue(chain);

    const options = documentQuery("actor-1", doc.id);

    await expect(queryClient().fetchQuery(options)).resolves.toEqual(doc);
    await expect(queryClient().fetchQuery(options)).resolves.toBeNull();
    await expect(queryClient().fetchQuery(options)).rejects.toEqual({
      code: "42501",
    });

    const retry = options.retry as (attempt: number, error: unknown) => boolean;
    expect(retry(0, { code: "42501" })).toBe(false);
    expect(retry(0, new Error("transient"))).toBe(true);
    expect(retry(1, new Error("transient"))).toBe(false);

    const refetchInterval = options.refetchInterval as (query: {
      state: { data: PortalDocument | null | undefined; error: unknown };
    }) => number | false;
    expect(refetchInterval({ state: { data: null, error: null } })).toBe(false);
    expect(
      refetchInterval({
        state: { data: undefined, error: new Error("transient") },
      }),
    ).toBe(60000);
  });

  it("falls back to REST with filters and cursor in documentsQuery and checks page bounds and retries", async () => {
    supabase.rpc.mockReturnValue(rpcResponse(null, missingRpc));
    const jobFile = {
      owner_id: "owner-1",
      job_id: "job-1",
      scope: "job_before",
    } as const;
    const firstPage = Array.from({ length: 250 }, (_, index) =>
      makeDoc({
        ...jobFile,
        id: `00000000-0000-4000-8000-${String(250 - index).padStart(12, "0")}`,
        created_at: "2026-03-01T10:00:00Z",
      }),
    );
    const secondPage = [
      makeDoc({
        ...jobFile,
        id: "00000000-0000-4000-8000-000000000000",
        created_at: "2026-03-01T09:00:00Z",
      }),
    ];

    const eqCalls: Array<[string, string]> = [];
    const lteCalls: Array<[string, string]> = [];
    const orCalls: string[] = [];
    const abortSignal = vi
      .fn()
      .mockResolvedValueOnce({ data: firstPage, error: null })
      .mockResolvedValueOnce({ data: secondPage, error: null })
      .mockResolvedValueOnce({ data: null, error: null })
      .mockResolvedValue({ data: null, error: { code: "50000" } });

    const chain = {
      select: vi.fn().mockReturnThis(),
      is: vi.fn().mockReturnThis(),
      order: vi.fn().mockReturnThis(),
      eq: vi.fn((col: string, val: string) => {
        eqCalls.push([col, val]);
        return chain;
      }),
      lte: vi.fn((col: string, val: string) => {
        lteCalls.push([col, val]);
        return chain;
      }),
      or: vi.fn((expr: string) => {
        orCalls.push(expr);
        return chain;
      }),
      range: vi.fn().mockReturnThis(),
      abortSignal,
    };
    supabase.from.mockReturnValue(chain);

    const client = queryClient();
    const scoped = documentsQuery("actor-1", "owner-1", "material", "job-1");
    await expect(client.fetchQuery(scoped)).resolves.toEqual([
      ...firstPage,
      ...secondPage,
    ]);
    expect(eqCalls).toContainEqual(["owner_id", "owner-1"]);
    expect(eqCalls).toContainEqual(["kind", "material"]);
    expect(eqCalls).toContainEqual(["job_id", "job-1"]);
    expect(lteCalls).toEqual([["created_at", "2026-03-01T10:00:00Z"]]);
    expect(orCalls).toEqual([
      `created_at.lt.2026-03-01T10:00:00Z,id.lt.${firstPage[249].id}`,
    ]);

    const unscoped = documentsQuery("actor-1");
    await expect(queryClient().fetchQuery(unscoped)).resolves.toEqual([]);
    await expect(queryClient().fetchQuery(unscoped)).rejects.toEqual({
      code: "50000",
    });

    supabase.rpc.mockReturnValue(rpcResponse("not-an-array", null));
    await expect(queryClient().fetchQuery(unscoped)).rejects.toThrow(
      "invalid_document_page",
    );

    const retry = scoped.retry as (attempt: number, error: unknown) => boolean;
    expect(retry(0, new InvalidDocumentCursor("bad"))).toBe(false);
    expect(retry(0, { code: "42501" })).toBe(false);
    expect(retry(0, new Error("transient"))).toBe(true);
    expect(retry(1, new Error("transient"))).toBe(false);

    const refetchInterval = scoped.refetchInterval as (query: {
      state: { data: PortalDocument[] | undefined; error: unknown };
    }) => number | false;
    expect(
      refetchInterval({
        state: {
          data: [
            makeDoc({ id: "b", status: "quarantined" }),
            makeDoc({ id: "a", status: "scanning" }),
          ],
          error: null,
        },
      }),
    ).toBe(3000);
  });
});
