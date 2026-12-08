import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RequestBriefPanel } from "./request-brief";
import type { RequestBriefView, RequestRevision } from "./request-brief-api";
import type { ClientRequest } from "./commission-api";
import i18n from "../../lib/i18n";

const fake = vi.hoisted(() => ({
  rpc: vi.fn(),
  setHeader: vi.fn(),
  auth: { getSession: vi.fn() },
  history: vi.fn(),
  upload: vi.fn(),
  download: vi.fn(),
  view: {} as RequestBriefView,
  save: null as null | Promise<unknown>,
  error: null as unknown,
}));
vi.mock("../../lib/supabase", () => ({ db: () => fake }));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: initialSession }),
}));
vi.mock("../files/api", () => ({
  acceptedFiles: ".txt,.pdf",
  uploadDocument: fake.upload,
}));
vi.mock("../learning/api", () => ({ downloadPortalDocument: fake.download }));
const clients: QueryClient[] = [];
const sessionId = "e699e307-f798-476c-a5c5-c28afe4d0110";
const otherSessionId = "e699e307-f798-476c-a5c5-c28afe4d0111";
const attachmentVersion = "e699e307-f798-476c-a5c5-c28afe4d0112";
function clientSession(id: string, revision: string) {
  const claims = btoa(JSON.stringify({ session_id: id, aal: "aal1" }));
  return {
    access_token: `fictional.${claims}.${revision}`,
    user: { id: "client-a" },
  };
}
const initialSession = clientSession(sessionId, "initial");
const request = {
  id: "request-a",
  time_zone: "Europe/Berlin",
  status: "submitted",
  sessions: [
    { starts_at: "2027-01-01T09:00:00Z", ends_at: "2027-01-01T10:00:00Z" },
  ],
} as ClientRequest;

function setup() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  clients.push(client);
  return render(
    <QueryClientProvider client={client}>
      <RequestBriefPanel actor="client-a" request={request} />
    </QueryClientProvider>,
  );
}

beforeEach(async () => {
  await i18n.changeLanguage("de");
  fake.view = {
    version: 1,
    editable: true,
    brief: {
      teaching_units: 1,
      unit_minutes: 45,
      instructions: "Original preparation",
      required_documents: ["Course outline"],
      documents: [],
    },
    documents: [],
  };
  fake.error = null;
  fake.history.mockReset().mockResolvedValue({ data: [], error: null });
  fake.save = null;
  fake.upload.mockReset();
  fake.download.mockReset();
  fake.setHeader.mockReset();
  fake.auth.getSession
    .mockReset()
    .mockResolvedValue({ data: { session: initialSession }, error: null });
  fake.rpc
    .mockReset()
    .mockImplementation((name: string, args: Record<string, unknown>) => {
      const response = {
        abortSignal: () => response,
        setHeader: (key: string, value: string) => {
          fake.setHeader(key, value);
          return response;
        },
        then: (resolve: (v: unknown) => unknown) => {
          if (name === "client_request_brief")
            return Promise.resolve({ data: fake.view, error: fake.error }).then(
              resolve,
            );
          if (name === "client_request_history")
            return fake.history(args).then(resolve);
          return Promise.resolve(fake.save ?? null).then(() => {
            if (fake.error) return resolve({ data: null, error: fake.error });
            const brief = args.p_brief as NonNullable<
              RequestBriefView["brief"]
            >;
            fake.view = {
              ...fake.view,
              version: fake.view.version + 1,
              brief,
              documents: brief.documents.map((document) => ({
                ...document,
                name: "brief.txt",
                sha256: "a".repeat(64),
              })),
            };
            return resolve({ data: fake.view.version, error: null });
          });
        },
      };
      return response;
    });
});
afterEach(() => {
  cleanup();
  clients.splice(0).forEach((c) => c.clear());
});

async function open() {
  await userEvent.click(
    screen.getByRole("button", {
      name: "Unterrichtsbedarf und Unterlagen",
    }),
  );
  await screen.findByText("Original preparation");
}

describe("Customer request brief", () => {
  it.each([
    ["refresh", sessionId, true],
    ["start a new native session", otherSessionId, false],
  ] as const)(
    "keeps attachment sharing scoped when the client's tokens %s during upload",
    async (_scenario, nextId, sameSession) => {
      let uploaded!: (value: unknown) => void;
      fake.upload.mockReturnValue(
        new Promise((resolve) => {
          uploaded = resolve;
        }),
      );
      setup();
      await open();
      const material = new File(["Fictional material"], "brief.txt", {
        type: "text/plain",
      });
      await userEvent.upload(
        screen.getByLabelText("Datei für diese Anfrage"),
        material,
      );
      await userEvent.click(
        screen.getByRole("button", {
          name: "Datei prüfen, hochladen und freigeben",
        }),
      );
      await waitFor(() =>
        expect(fake.upload).toHaveBeenCalledWith(material, {
          scope: "personal",
          kind: "material",
          expectedActor: "client-a",
          expectedSession: initialSession,
        }),
      );
      const nextSession = clientSession(nextId, "next");
      fake.auth.getSession.mockResolvedValue({
        data: { session: nextSession },
        error: null,
      });
      await act(async () =>
        uploaded({
          id: "e699e307-f798-476c-a5c5-c28afe4d0113",
          current_version_id: attachmentVersion,
          status: "clean",
        }),
      );
      if (sameSession) {
        // The refetched version remounts the editor. Assert the server-confirmed
        // attachment rendered from that projection after the upload and save.
        expect(await screen.findByText("brief.txt · Material")).toBeVisible();
        expect(fake.rpc).toHaveBeenCalledWith(
          "save_client_request_brief",
          expect.objectContaining({
            p_request_id: "request-a",
            p_expected_version: 1,
            p_brief: expect.objectContaining({
              documents: [
                { version_id: attachmentVersion, category: "material" },
              ],
            }),
          }),
        );
        expect(fake.setHeader).toHaveBeenCalledExactlyOnceWith(
          "Authorization",
          `Bearer ${nextSession.access_token}`,
        );
      } else {
        await screen.findByText(/Speichern nicht bestätigt/);
        expect(
          screen.queryByText("brief.txt · Material"),
        ).not.toBeInTheDocument();
        expect(
          fake.rpc.mock.calls.some(
            ([name]) => name === "save_client_request_brief",
          ),
        ).toBe(false);
      }
    },
  );

  it("retains an editable draft and old server version when a real CAS save is refused", async () => {
    setup();
    await open();
    await userEvent.click(
      screen.getByRole("button", {
        name: "Anforderungsprofil bearbeiten",
      }),
    );
    const field = screen.getByLabelText("Hinweise zur Kursvorbereitung", {});
    await userEvent.clear(field);
    await userEvent.type(field, "Review this preserved draft");
    fake.error = { code: "40001" };
    await userEvent.click(
      screen.getByRole("button", {
        name: "Anforderungen speichern",
      }),
    );
    await screen.findByText(/Speichern nicht bestätigt/);
    expect(field).toHaveValue("Review this preserved draft");
    expect(screen.getByText("Original preparation")).toBeVisible();
    expect(fake.rpc).toHaveBeenCalledWith(
      "save_client_request_brief",
      expect.objectContaining({
        p_request_id: "request-a",
        p_expected_version: 1,
        p_brief: expect.objectContaining({
          instructions: "Review this preserved draft",
        }),
      }),
    );
  });
  it("waits for server confirmation and blocks double submission while preserving visible committed facts", async () => {
    let release!: () => void;
    fake.save = new Promise<void>((resolve) => {
      release = resolve;
    });
    setup();
    await open();
    await userEvent.click(
      screen.getByRole("button", {
        name: "Anforderungsprofil bearbeiten",
      }),
    );
    const field = screen.getByLabelText("Hinweise zur Kursvorbereitung", {});
    await userEvent.clear(field);
    await userEvent.type(field, "Confirmed new brief");
    const save = screen.getByRole("button", {
      name: "Anforderungen speichern",
    });
    await userEvent.click(save);
    expect(save).toBeDisabled();
    expect(screen.getByText("Original preparation")).toBeVisible();
    expect(
      fake.rpc.mock.calls.filter(
        ([name]) => name === "save_client_request_brief",
      ),
    ).toHaveLength(1);
    await act(async () => release());
    await screen.findByText("Confirmed new brief");
    expect(screen.queryByText("Original preparation")).not.toBeInTheDocument();
  });
  it("rejects teaching time longer than the sessions without sending a mutation", async () => {
    setup();
    await open();
    await userEvent.click(
      screen.getByRole("button", {
        name: "Anforderungsprofil bearbeiten",
      }),
    );
    const units = screen.getByLabelText("Benötigte Unterrichtseinheiten", {});
    await userEvent.clear(units);
    await userEvent.type(units, "2");
    await userEvent.click(
      screen.getByRole("button", {
        name: "Anforderungen speichern",
      }),
    );
    await screen.findByText(/Bitte prüfe ganze Unterrichtseinheiten/);
    expect(
      fake.rpc.mock.calls.some(
        ([name]) => name === "save_client_request_brief",
      ),
    ).toBe(false);
  });
  it("keeps published requests read-only while authorized document downloads target the exact request/version", async () => {
    fake.view.editable = false;
    fake.view.documents = [
      {
        version_id: "exact-old-version",
        name: "Agreed-material.pdf",
        category: "material",
        sha256: "a".repeat(64),
      },
    ];
    setup();
    await open();
    expect(
      screen.queryByRole("button", {
        name: "Anforderungsprofil bearbeiten",
      }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByLabelText("Datei für diese Anfrage", { exact: true }),
    ).not.toBeInTheDocument();
    await userEvent.click(
      screen.getByRole("button", { name: "Herunterladen" }),
    );
    await waitFor(() =>
      expect(fake.download).toHaveBeenCalledWith(
        {
          kind: "request_resource",
          request_id: "request-a",
          id: "exact-old-version",
        },
        "Agreed-material.pdf",
      ),
    );
    await act(async () => {
      await i18n.changeLanguage("en");
    });
    expect(
      screen.getByText("Published or cancelled requests are read-only."),
    ).toBeVisible();
    expect(screen.getByRole("button", { name: "Download" })).toBeVisible();
  });
});

it.each([
  ["a network failure", "", 0, true],
  ["a gateway outage", "", 503, true],
  ["lost access", "42501", 403, false],
  ["an expired session", "PGRST301", 401, false],
  ["an unexpected server error", "", 500, false],
] as const)(
  "handles %s while loading earlier request revisions",
  async (_scenario, code, status, preserveHistory) => {
    const initial: RequestRevision[] = Array.from(
      { length: 25 },
      (_, offset) => {
        const version = 30 - offset;
        return {
          id: version,
          event: "submitted",
          created_at: "2035-01-01T00:00:00Z",
          snapshot: {
            status: "submitted",
            brief_version: version,
            brief: null,
            payload: { title: `Fictional request revision ${version}` },
            job_id: null,
          },
        };
      },
    );
    fake.history
      .mockResolvedValueOnce({ data: initial, error: null })
      .mockResolvedValueOnce({ data: null, error: { code }, status })
      .mockResolvedValueOnce({
        data: [
          {
            ...initial[0],
            id: 5,
            snapshot: {
              ...initial[0].snapshot,
              payload: { title: "Earlier fictional revision" },
            },
          },
        ],
        error: null,
      });
    const user = userEvent.setup();
    setup();
    await user.click(
      screen.getByRole("button", { name: "Unterrichtsbedarf und Unterlagen" }),
    );
    const first = await screen.findByText("Fictional request revision 30");
    await user.click(
      screen.getByRole("button", { name: "Ältere Änderungen laden" }),
    );
    const retry = await screen.findByRole("button", {
      name: preserveHistory
        ? "Weitere Ergebnisse erneut laden"
        : "Erneut versuchen",
    });
    if (!preserveHistory) {
      expect(first).not.toBeInTheDocument();
      return;
    }
    expect(first).toBeVisible();
    await user.click(retry);
    expect(await screen.findByText("Earlier fictional revision")).toBeVisible();
    expect(first).toBeVisible();
    expect(fake.history.mock.calls[2]).toEqual(fake.history.mock.calls[1]);
  },
);
