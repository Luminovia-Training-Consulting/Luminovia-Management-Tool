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
  saveJson: vi.fn(),
  from: vi.fn(),
  rpc: vi.fn(),
  imported: vi.fn(),
  planning: vi.fn(),
  reviewDetail: vi.fn(),
  bindInternal: vi.fn(),
}));
vi.mock("../../lib/blob-download", () => ({
  saveBlob: mocks.saveBlob,
  saveJson: mocks.saveJson,
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({ from: mocks.from, rpc: mocks.rpc }),
}));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: "admin" } } }),
}));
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
  bindTrainingBlockInternalDocuments: mocks.bindInternal,
  respondToTrainingBlock: mocks.response,
  trainingBlockImportsQuery: (actor: string, company: string) => ({
    queryKey: ["training-blocks", "imports", actor, company],
    queryFn: mocks.imported,
    enabled: Boolean(company),
  }),
  trainingBlockInternalScheduleQuery: (actor: string, company: string) => ({
    queryKey: ["training-blocks", "schedule", actor, company],
    queryFn: mocks.planning,
  }),
  trainingBlockReviewQuery: (actor: string, jobId: string) => ({
    queryKey: ["training-blocks", "review", actor, jobId],
    queryFn: mocks.reviewDetail,
  }),
}));

let client: QueryClient;
beforeEach(async () => {
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  mocks.imported.mockResolvedValue([]);
  mocks.planning.mockResolvedValue([]);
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
    expect(mocks.saveJson).toHaveBeenCalledExactlyOnceWith(
      expect.objectContaining({ schema_version: 2 }),
      "luminovia-unterrichtsbloecke-v2-vorlage.json",
    );
    expect(mocks.preview).not.toHaveBeenCalled();
    expect(mocks.commit).not.toHaveBeenCalled();
  });

  it("keeps the validated source separate from the server report", async () => {
    const user = userEvent.setup();
    const manifest = new Blob(["{}"]);
    mocks.read.mockResolvedValue({ payload, manifest, files: new Map() });
    const rows = [
      {
        ...draft,
        job_id: "id",
        status: "draft",
        session_count: 1,
        starts_at: "2027-01-12T09:00:00+01:00",
        ends_at: "2027-01-12T11:00:00+01:00",
      },
    ];
    mocks.imported.mockResolvedValue(rows);
    show(<TrainingBlockImportPanel actor="admin" />);
    await user.selectOptions(
      await screen.findByLabelText("Unternehmen"),
      "org",
    );
    await user.click(
      await screen.findByRole("button", {
        name: "Auftragsbericht als JSON exportieren",
      }),
    );
    expect(mocks.saveJson).toHaveBeenCalledWith(
      {
        format: "training-block-import-report-v1",
        organisation_id: "org",
        assignments: rows,
      },
      expect.any(String),
    );
    await user.upload(
      screen.getByLabelText("Portalpaket (JSON oder ZIP)"),
      new File(["{}"], "sample.json", { type: "application/json" }),
    );
    await user.click(
      await screen.findByRole("button", {
        name: "Geprüfte Quelldatei als JSON exportieren",
      }),
    );
    expect(mocks.saveBlob).toHaveBeenCalledWith(
      manifest,
      "luminovia-unterrichtsbloecke-v2.json",
    );
    expect(mocks.preview).not.toHaveBeenCalled();
    expect(mocks.commit).not.toHaveBeenCalled();
  });

  it("shows a safe correction and code for duplicate blocks", async () => {
    mocks.read.mockRejectedValue({
      code: "duplicate_block",
      message: "private input",
    });
    show(<TrainingBlockImportPanel actor="admin" />);
    await userEvent.upload(
      screen.getByLabelText("Portalpaket (JSON oder ZIP)"),
      new File(["{}"], "sample.json", { type: "application/json" }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent("source_key");
    expect(screen.getByRole("alert")).toHaveTextContent("TB-DUPLICATE");
    expect(screen.queryByText(/private input/)).toBeNull();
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

  it("reuses an existing current PDF by exact metadata for both references without local bytes", async () => {
    const user = userEvent.setup();
    const document = {
      sha256: "a".repeat(64),
      bytes: 42,
      name: "Beispiel.pdf",
      path: "Building Blocks/Beispiel.pdf",
    };
    const imported = {
      ...draft,
      job_id: "job-a",
      department: "it",
      status: "draft",
      provisional: false,
      session_count: 2,
      scheduled_minutes: 120,
      starts_at: "2027-01-12T09:00:00+01:00",
      ends_at: "2027-01-12T11:00:00+01:00",
    };
    mocks.imported.mockResolvedValue([imported]);
    mocks.planning.mockResolvedValue([
      { external_id: "planning-a", documents: [document] },
    ]);
    mocks.reviewDetail.mockResolvedValue({
      ...detail,
      status: "draft",
      management: true,
      documents: [document],
    });
    mocks.review.mockResolvedValue(detail);
    mocks.bindInternal.mockResolvedValue(undefined);
    mocks.read.mockResolvedValue({
      payload: {
        jobs: [{ ...draft, documents: [document] }],
        internal_schedule: [
          { external_id: "planning-a", documents: [document] },
        ],
      },
      files: new Map(),
    });
    mocks.preview.mockResolvedValue(preview);
    mocks.commit.mockResolvedValue({ ...preview, imported: 1 });

    const readDocuments = {
      select: vi.fn().mockReturnThis(),
      eq: vi.fn().mockReturnThis(),
      is: vi.fn().mockReturnThis(),
      order: vi.fn().mockReturnThis(),
      limit: vi.fn().mockReturnThis(),
      maybeSingle: vi.fn().mockResolvedValue({
        data: {
          id: "file-from-another-upload",
          client_id: "different-client-id",
          current: {
            id: "current-clean-version",
            document_id: "file-from-another-upload",
          },
        },
        error: null,
      }),
    };
    mocks.from.mockReturnValue(readDocuments);
    mocks.rpc.mockImplementation((name: string) => {
      const result = Promise.resolve({
        data: name === "document_index" ? "current-clean-version" : null,
        error: null,
      });
      const request = Object.assign(result, {
        setHeader: () => request,
        abortSignal: () => request,
      });
      return request;
    });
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
    await user.click(
      await screen.findByRole("checkbox", { name: /Ich bestätige den Import/ }),
    );
    await user.click(screen.getByRole("button", { name: "Import bestätigen" }));
    await user.click(
      await screen.findByRole("button", {
        name: "Geprüfte PDFs privat übernehmen",
      }),
    );

    await waitFor(() =>
      expect(mocks.bindInternal).toHaveBeenCalledWith("org", [
        {
          external_id: "planning-a",
          sha256: document.sha256,
          document_version_id: "current-clean-version",
        },
      ]),
    );
    expect(mocks.review).toHaveBeenCalledWith("job-a", 1, "review", {
      document_links: [
        {
          sha256: document.sha256,
          document_version_id: "current-clean-version",
          release_to_lecturers: false,
        },
      ],
    });
    expect(mocks.rpc).toHaveBeenCalledWith("document_index", {
      p_lookup: "own_pdf",
      owner: "admin",
      sha256: document.sha256,
      bytes: document.bytes,
    });
    expect(mocks.from).not.toHaveBeenCalled();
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

  it("uses the current booking and native reviewed handover for a filled block", async () => {
    const user = userEvent.setup();
    const readCandidates = vi.fn().mockResolvedValue({
      error: null,
      data: [
        {
          id: "lecturer-b",
          name: "Neue Lehrkraft",
          eligibility: "eligible",
          terms_version: 3,
          quote: null,
        },
      ],
    });
    mocks.rpc.mockImplementation((name: string) => {
      if (name === "job_lifecycle") {
        return {
          abortSignal: async () => ({
            error: null,
            data: {
              can_manage: true,
              version: 7,
              replaceable_claim_ids: ["claim-a"],
              claims: [
                {
                  id: "claim-a",
                  status: "confirmed",
                  lecturer_name: "Bisherige Lehrkraft",
                },
              ],
            },
          }),
        };
      }
      if (name === "job_replacement_candidates") {
        return { abortSignal: readCandidates };
      }
      return Promise.resolve({
        error: null,
        data: { status: "confirmed", claim_id: "claim-b" },
      });
    });
    show(
      <TrainingBlockManagement
        actor="admin"
        detail={{ ...detail, management: true, status: "filled" }}
      />,
    );
    await user.click(
      await screen.findByRole("button", { name: "Dozent:in wechseln" }),
    );
    await user.selectOptions(
      await screen.findByLabelText("Dozent:in", { exact: true }),
      "lecturer-b",
    );
    expect(mocks.rpc).toHaveBeenCalledWith("job_replacement_candidates", {
      p_claim_id: "claim-a",
      p_search: "",
    });
    expect(readCandidates).toHaveBeenCalledWith(expect.any(AbortSignal));
    await user.type(
      screen.getByLabelText("Grund für den Wechsel"),
      "Wechsel abgestimmt",
    );
    await user.click(
      screen.getByRole("button", { name: "Dozentenwechsel bestätigen" }),
    );
    await waitFor(() =>
      expect(mocks.rpc).toHaveBeenCalledWith(
        "replace_job_lecturer",
        expect.objectContaining({
          p_claim_id: "claim-a",
          p_lecturer_id: "lecturer-b",
          p_expected_job_version: 7,
          p_terms_version: 3,
          p_reason: "Wechsel abgestimmt",
        }),
      ),
    );
  });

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
