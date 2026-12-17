/** File details use the exact authorized current-version lookup and localized labels. */
import { afterEach, expect, it, vi } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import i18n from "../../lib/i18n";
import { DocumentDetails } from "./files";
import type { PortalDocument } from "./api";

const state = vi.hoisted(() => ({ rpc: vi.fn() }));
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc: state.rpc }) }));
function response(data: unknown, error: unknown = null) {
  const promise = Promise.resolve({ data, error });
  return Object.assign(promise, {
    setHeader: () => promise,
    abortSignal: () => promise,
  });
}
const file: PortalDocument = {
  id: "file",
  owner_id: "actor",
  uploaded_by: "actor",
  scope: "personal",
  kind: "material",
  room_id: null,
  job_id: null,
  original_name: "Example.pdf",
  mime_type: "application/pdf",
  size_bytes: 1234,
  status: "clean",
  current_version_id: "v2",
  created_at: "2026-01-01T00:00:00Z",
  deleted_at: null,
};
afterEach(async () => {
  cleanup();
  vi.clearAllMocks();
  await i18n.changeLanguage("de");
});
it.each([
  ["de", "Dateityp", "Aktuelle Version", "Format geprüft"],
  ["en", "File type", "Current version", "Format checked"],
])("shows fresh details in %s", async (language, type, version, scan) => {
  await i18n.changeLanguage(language);
  state.rpc.mockReturnValue(response([{ id: "v2", version: 2 }]));
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <DocumentDetails file={file} actor="actor" />
    </QueryClientProvider>,
  );
  expect(screen.getByText("Example.pdf")).toBeTruthy();
  expect(screen.getByText(type)).toBeTruthy();
  expect(screen.getByText("application/pdf")).toBeTruthy();
  expect(screen.getByText(scan)).toBeTruthy();
  expect(screen.getByText(version)).toBeTruthy();
  expect(await screen.findByText("2")).toBeTruthy();
  expect(state.rpc).toHaveBeenCalledWith("document_index", {
    p_lookup: "versions",
    document: "file",
    version: "v2",
    before: undefined,
  });
  client.clear();
});
it.each([
  ["de", "bei aktiviertem Malware-Schutz"],
  ["en", "if enabled for this installation"],
])(
  "describes when the additional malware check applies in %s",
  async (language, notice) => {
    await i18n.changeLanguage(language);
    const copy = i18n.t("types", { ns: "files" });
    expect(copy.toLowerCase()).toContain(notice.toLowerCase());
  },
);
it("does not reuse another version when the authorized lookup fails", async () => {
  state.rpc.mockReturnValue(response(null, { code: "42501" }));
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <DocumentDetails file={file} actor="actor" />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Nicht verfügbar")).toBeTruthy();
  client.clear();
});
