import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ReactNode } from "react";
import i18n from "../../lib/i18n";
import { TrainingBlockImportPanel } from "./admin";
import {
  TrainingBlockDocuments,
  TrainingBlockManagement,
  TrainingBlockResponse,
} from "./job";
import type { TrainingBlockReview } from "./api";

const mocks = vi.hoisted(() => ({
  read: vi.fn(),
  preview: vi.fn(),
  commit: vi.fn(),
  review: vi.fn(),
  response: vi.fn(),
  attach: vi.fn(),
  download: vi.fn(),
  saveBlob: vi.fn(),
}));
vi.mock("../../lib/blob-download", () => ({ saveBlob: mocks.saveBlob }));
vi.mock("./package", () => ({
  readTrainingBlockPackage: mocks.read,
  verifyTrainingBlockFiles: vi.fn(),
}));
vi.mock("../files/api", () => ({
  uploadDocument: mocks.attach,
  saveDownload: mocks.download,
}));
vi.mock("../operations/data", () => ({
  orgQuery: (actor: string) => ({
    queryKey: ["companies", actor],
    queryFn: async () => [
      { id: "org", name: "Beispielakademie", archived_at: null },
    ],
  }),
}));
vi.mock("./api", async (load) => ({
  ...(await load<typeof import("./api")>()),
  previewTrainingBlocks: mocks.preview,
  importTrainingBlocks: mocks.commit,
  reviewTrainingBlock: mocks.review,
  respondToTrainingBlock: mocks.response,
  trainingBlockImportsQuery: (actor: string, company: string) => ({
    queryKey: ["training-blocks", "imports", actor, company],
    queryFn: async () => [],
    enabled: Boolean(company),
  }),
}));

let client: QueryClient;
beforeEach(async () => {
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  await i18n.changeLanguage("de");
});
afterEach(() => {
  cleanup();
  client.clear();
  vi.resetAllMocks();
});
function show(element: ReactNode) {
  return render(
    <QueryClientProvider client={client}>
      <MemoryRouter>{element}</MemoryRouter>
    </QueryClientProvider>,
  );
}

const draft = {
  external_id: "block-a",
  title: "Beispielmodul",
  review_flags: [],
};
const payload = { jobs: [draft], internal_schedule: [] };
const preview = {
  review_token: "preview-token",
  blocks: [
    {
      external_id: "block-a",
      decision: "new",
      session_count: 2,
      provisional: true,
    },
  ],
  internal_rows: 0,
};
const detail: TrainingBlockReview = {
  job_id: "job-a",
  version: 1,
  status: "published",
  title: "Beispielmodul",
  code: "EX1",
  department: "Beispielbereich",
  provisional: false,
  document_status: "unavailable",
  sessions: [],
  scheduled_minutes: 0,
  lecturer_fee_cents: 200000,
  currency: "EUR",
  contact: "Luminovia Management",
  response: "none",
  eligibility: "reserve",
  management: false,
};

const notice = "Unter Vorbehalt – Absage bis zu 1 Monat vorher möglich";
const provisionalDraft: TrainingBlockReview = {
  ...detail,
  status: "draft",
  provisional: true,
  management: true,
  description: "Geprüfter Inhalt",
  terms: "Geprüfte Bedingungen",
  delivery_type: "online",
};

async function confirmReview(user: ReturnType<typeof userEvent.setup>) {
  await user.type(
    screen.getByLabelText("Interne Begründung"),
    "Abstimmung bestätigt",
  );
  await user.click(
    screen.getByRole("checkbox", {
      name: "Ich bestätige die angezeigte Prüfung und Aktion.",
    }),
  );
}

describe("reviewed training block workflow", () => {
  it("downloads the JSON template without creating or previewing an import", async () => {
    const user = userEvent.setup();
    show(<TrainingBlockImportPanel actor="admin" />);
    await user.click(
      screen.getByRole("button", { name: "JSON-Vorlage herunterladen" }),
    );
    expect(mocks.saveBlob).toHaveBeenCalledExactlyOnceWith(
      expect.objectContaining({ type: "application/json" }),
      "luminovia-unterrichtsbloecke-v2-vorlage.json",
    );
    expect(mocks.preview).not.toHaveBeenCalled();
    expect(mocks.commit).not.toHaveBeenCalled();
  });

  it("creates drafts only after an operator confirms the reviewed preview", async () => {
    const user = userEvent.setup();
    mocks.read.mockResolvedValue({ payload, files: new Map() });
    mocks.preview.mockResolvedValue(preview);
    mocks.commit.mockResolvedValue({ ...preview, imported: 1 });
    show(<TrainingBlockImportPanel actor="admin" />);
    await user.selectOptions(
      await screen.findByLabelText("Unternehmen"),
      "org",
    );
    await user.upload(
      screen.getByLabelText("Portalpaket (JSON oder ZIP)"),
      new File(["{}"], "sample.json", { type: "application/json" }),
    );
    await user.click(
      await screen.findByRole("button", { name: "Importvorschau prüfen" }),
    );
    expect(await screen.findByText(/Unter Vorbehalt/)).toBeVisible();
    const commit = screen.getByRole("button", { name: "Import bestätigen" });
    expect(commit).toBeDisabled();
    expect(mocks.commit).not.toHaveBeenCalled();
    await user.click(
      screen.getByRole("checkbox", { name: /Ich bestätige den Import/ }),
    );
    await user.click(commit);
    await waitFor(() =>
      expect(mocks.commit).toHaveBeenCalledWith(
        "org",
        payload,
        "preview-token",
      ),
    );
    expect(
      await screen.findByText("1 neue Entwürfe wurden angelegt."),
    ).toBeVisible();
    expect(mocks.attach).not.toHaveBeenCalled();
  });

  it("offers a first-use request without displaying a binding allocation action", async () => {
    const user = userEvent.setup();
    mocks.response.mockResolvedValue({ ...detail, response: "reserved" });
    show(<TrainingBlockResponse actor="lecturer" detail={detail} />);
    expect(
      screen.queryByRole("button", { name: "Auftrag übernehmen" }),
    ).not.toBeInTheDocument();
    await user.click(
      screen.getByRole("button", { name: "Ersteinsatz zur Prüfung vormerken" }),
    );
    await waitFor(() =>
      expect(mocks.response).toHaveBeenCalledWith("job-a", "reserve"),
    );
  });

  it("allows interest without a first-use reservation while provisionally published", async () => {
    const user = userEvent.setup();
    const offer = {
      ...detail,
      provisional: true,
      eligibility: "interest",
    } as const;
    mocks.response.mockResolvedValue({ ...offer, response: "interested" });
    show(<TrainingBlockResponse actor="lecturer" detail={offer} />);
    expect(
      screen.queryByRole("button", { name: /Ersteinsatz/ }),
    ).not.toBeInTheDocument();
    await user.click(
      screen.getByRole("button", { name: "Interesse bekunden" }),
    );
    await waitFor(() =>
      expect(mocks.response).toHaveBeenCalledWith("job-a", "interest"),
    );
  });

  it("saves the cancellation notice once in each public field", async () => {
    const user = userEvent.setup();
    mocks.review.mockResolvedValue(provisionalDraft);
    show(
      <TrainingBlockManagement
        actor="admin"
        detail={{ ...provisionalDraft, title: `${notice} · ${detail.title}` }}
      />,
    );
    await confirmReview(user);
    await user.click(screen.getByRole("button", { name: "Prüfung speichern" }));
    await waitFor(() =>
      expect(mocks.review).toHaveBeenCalledWith(
        "job-a",
        1,
        "review",
        expect.objectContaining({
          title: `${notice} · ${detail.title}`,
          description: `${notice}\n\nGeprüfter Inhalt`,
        }),
      ),
    );
  });

  it.each([true, false])(
    "keeps publishing and clearing separate (publish %s)",
    async (publish) => {
      const user = userEvent.setup();
      const ready = {
        ...provisionalDraft,
        publication_ready: true,
        title: `${notice} · ${detail.title}`,
        description: `${notice}\n\nGeprüfter Inhalt`,
      };
      mocks.review.mockResolvedValue(ready);
      show(<TrainingBlockManagement actor="admin" detail={ready} />);
      await confirmReview(user);
      if (publish) {
        await user.click(
          screen.getByRole("button", {
            name: "Unter Vorbehalt veröffentlichen",
          }),
        );
        await waitFor(() =>
          expect(mocks.review).toHaveBeenCalledWith("job-a", 1, "publish", {
            reason: "Abstimmung bestätigt",
          }),
        );
      } else {
        await user.click(
          screen.getByRole("button", {
            name: "Vorbehalt ausdrücklich aufheben",
          }),
        );
        await waitFor(() =>
          expect(mocks.review).toHaveBeenCalledWith("job-a", 1, "review", {
            reason: "Abstimmung bestätigt",
            clear_provisional: true,
            title: detail.title,
            description: "Geprüfter Inhalt",
          }),
        );
      }
    },
  );

  it("downloads only the exact authorized document version", async () => {
    const user = userEvent.setup();
    mocks.download.mockResolvedValue(undefined);
    const { rerender } = show(<TrainingBlockDocuments detail={detail} />);
    expect(screen.queryByRole("button")).not.toBeInTheDocument();
    rerender(
      <QueryClientProvider client={client}>
        <TrainingBlockDocuments
          detail={{
            ...detail,
            documents: [
              {
                name: "Beispiel.pdf",
                document_id: "document-a",
                document_version_id: "version-b",
              },
            ],
          }}
        />
      </QueryClientProvider>,
    );
    await user.click(screen.getByRole("button", { name: "Beispiel.pdf" }));
    await waitFor(() =>
      expect(mocks.download).toHaveBeenCalledWith(
        "document-a",
        "Beispiel.pdf",
        "version-b",
      ),
    );
  });
});
