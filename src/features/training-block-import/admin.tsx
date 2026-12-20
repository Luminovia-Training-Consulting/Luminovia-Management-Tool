import { useId, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { TransferDiagnostic } from "../../components/transfer-diagnostic";
import { Button } from "../../components/ui/button";
import { saveBlob, saveJson } from "../../lib/blob-download";
import { dateTimeRange } from "../../lib/dates";
import { useOnline } from "../../lib/online";
import { saveDownload, uploadDocument } from "../files/api";
import { orgQuery } from "../operations/data";
import {
  bindTrainingBlockInternalDocuments,
  findStoredTrainingBlockPdf,
  importTrainingBlocks,
  previewTrainingBlocks,
  reviewTrainingBlock,
  trainingBlockImportsQuery,
  trainingBlockInternalScheduleQuery,
  trainingBlockReviewQuery,
} from "./api";
import {
  readTrainingBlockPackage,
  verifyTrainingBlockFiles,
  type TrainingBlockDocument,
} from "./package";
import {
  trainingBlockDepartment,
  trainingBlockReviewLabel,
} from "./review-labels";
import templateJson from "./template.json";

type Source = Awaited<ReturnType<typeof readTrainingBlockPackage>>;
const berlin = "Europe/Berlin";

/** An identical verified PDF can safely retry its existing private file upload. */
function uploadKey(digest: string) {
  return `${digest.slice(0, 8)}-${digest.slice(8, 12)}-5${digest.slice(13, 16)}-8${digest.slice(17, 20)}-${digest.slice(20, 32)}`;
}

function packageFailure(error: unknown, de: boolean) {
  const code =
    error && typeof error === "object" && "code" in error ? error.code : null;
  switch (code) {
    case "duplicate_block":
      return de
        ? "Vergib für jeden Block einen eindeutigen source_key. (TB-DUPLICATE)"
        : "Use a unique source_key for every block. (TB-DUPLICATE)";
    case "invalid_sessions":
      return de
        ? "Prüfe Reihenfolge, Überschneidungen, Zeitzone Europe/Berlin und Minutensummen der Termine für 2027. (TB-SESSIONS)"
        : "Check the order, overlaps, Europe/Berlin offsets and minute totals of the 2027 sessions. (TB-SESSIONS)";
    case "invalid_document":
      return de
        ? "Prüfe PDF-Dateinamen, Größe und SHA-256 im Ordner Building Blocks. (TB-PDF)"
        : "Check PDF names, sizes and SHA-256 values in Building Blocks. (TB-PDF)";
    case "invalid_archive":
      return de
        ? "Nutze ein unverschlüsseltes ZIP bis 32 MiB mit genau einer JSON-Datei im Hauptordner. (TB-ZIP)"
        : "Use an unencrypted ZIP up to 32 MiB with one JSON file at the top level. (TB-ZIP)";
    default:
      return de
        ? "Prüfe UTF-8, Vorlagenversion 2, Block- und Terminsummen sowie die JSON-Größe bis 4 MiB. (TB-JSON)"
        : "Check UTF-8, template version 2, block and session totals and the 4 MiB JSON limit. (TB-JSON)";
  }
}

export function TrainingBlockImportPanel({ actor }: { actor: string }) {
  const { t, i18n } = useTranslation();
  const de = i18n.language.startsWith("de");
  const text = (german: string, english: string) => (de ? german : english);
  const online = useOnline();
  const client = useQueryClient();
  const inputId = useId();
  const [organisation, setOrganisation] = useState("");
  const [source, setSource] = useState<Source | null>(null);
  const [confirmed, setConfirmed] = useState(false);
  const [showPlanning, setShowPlanning] = useState(false);
  const companies = useQuery(orgQuery(actor));
  const imports = useQuery(trainingBlockImportsQuery(actor, organisation));
  const schedule = useQuery({
    ...trainingBlockInternalScheduleQuery(actor, organisation),
    enabled: showPlanning && Boolean(organisation),
  });
  const read = useMutation({
    mutationFn: readTrainingBlockPackage,
    onSuccess: setSource,
  });
  const supplement = useMutation({
    mutationFn: async (items: File[]) => {
      if (!source) throw new Error("package_required");
      const verified = await verifyTrainingBlockFiles(source.payload, items);
      return {
        ...source,
        files: new Map([...source.files, ...verified]),
      };
    },
    onSuccess: setSource,
  });
  const review = useMutation({
    mutationFn: () => {
      if (!source || !organisation) throw new Error("package_required");
      return previewTrainingBlocks(organisation, source.payload);
    },
  });
  const commit = useMutation({
    mutationFn: () => {
      if (!source || !organisation || !confirmed || !review.data)
        throw new Error("review_required");
      return importTrainingBlocks(
        organisation,
        source.payload,
        review.data.review_token,
      );
    },
    onSuccess: async () => {
      setConfirmed(false);
      await client.invalidateQueries({ queryKey: ["training-blocks"] });
    },
  });
  const attach = useMutation({
    mutationFn: async () => {
      if (!source || !commit.data || !organisation)
        throw new Error("import_required");
      const { files } = source;
      const [imported, planning] = await Promise.all([
        client.fetchQuery(trainingBlockImportsQuery(actor, organisation)),
        client.fetchQuery(
          trainingBlockInternalScheduleQuery(actor, organisation),
        ),
      ]);
      const permitted = new Set(
        commit.data.blocks
          .filter(
            ({ decision }) => decision === "new" || decision === "unchanged",
          )
          .map(({ external_id }) => external_id),
      );
      const versions = new Map<string, string | null>();
      const candidates = imported.filter((item) =>
        permitted.has(item.external_id),
      );
      const details = await Promise.all(
        candidates.map(async (item) => {
          const block = source.payload.jobs.find(
            ({ external_id }) => external_id === item.external_id,
          );
          if (!block?.documents.length) return null;
          const detail = await client.fetchQuery(
            trainingBlockReviewQuery(actor, item.job_id),
          );
          if (!detail?.management || detail.status !== "draft") return null;
          return { detail, references: block.documents };
        }),
      );
      async function verifiedVersion(reference: TrainingBlockDocument) {
        const digest = reference.sha256;
        if (versions.has(digest)) return versions.get(digest) ?? null;
        const existing = await findStoredTrainingBlockPdf(actor, reference);
        const file = files.get(digest);
        if (existing || !file) {
          versions.set(digest, existing);
          return existing;
        }
        const uploaded = await uploadDocument(file, {
          scope: "personal",
          clientId: uploadKey(digest),
          expectedActor: actor,
        });
        if (uploaded.status !== "clean" || !uploaded.current_version_id)
          throw new Error("document_not_ready");
        versions.set(digest, uploaded.current_version_id);
        return uploaded.current_version_id;
      }
      for (const entry of details) {
        if (!entry) continue;
        const { detail, references } = entry;
        const links = [];
        for (const reference of references) {
          const { sha256 } = reference;
          if (
            detail.documents?.some(
              (entry) => entry.sha256 === sha256 && entry.document_version_id,
            )
          )
            continue;
          const version = await verifiedVersion(reference);
          if (!version) continue;
          links.push({
            sha256,
            document_version_id: version,
            release_to_lecturers: false,
          });
        }
        if (links.length)
          await reviewTrainingBlock(detail.job_id, detail.version, "review", {
            document_links: links,
          });
      }
      const internalLinks = [];
      const sourcePlanning = new Map(
        source.payload.internal_schedule.map((row) => [
          row.external_id,
          row.documents,
        ]),
      );
      for (const row of planning) {
        for (const reference of sourcePlanning.get(row.external_id) ?? []) {
          const document = row.documents?.find(
            ({ sha256 }) => sha256 === reference.sha256,
          );
          if (!document || document.document_version_id) continue;
          const version = await verifiedVersion(reference);
          if (!version) continue;
          internalLinks.push({
            external_id: row.external_id,
            sha256: reference.sha256,
            document_version_id: version,
          });
        }
      }
      if (internalLinks.length)
        await bindTrainingBlockInternalDocuments(organisation, internalLinks);
      return [...versions.values()].filter((version) => version === null)
        .length;
    },
    onSettled: async () =>
      client.invalidateQueries({ queryKey: ["training-blocks"] }),
  });
  const exportJson = useMutation({
    mutationFn: async (kind: "manifest" | "report" | "template") => {
      if (kind === "template") {
        saveJson(templateJson, "luminovia-unterrichtsbloecke-v2-vorlage.json");
      } else if (kind === "manifest" && source) {
        saveBlob(source.manifest, "luminovia-unterrichtsbloecke-v2.json");
      } else if (kind === "report" && organisation && imports.isSuccess) {
        saveJson(
          {
            format: "training-block-import-report-v1",
            organisation_id: organisation,
            assignments: imports.data,
          },
          "luminovia-unterrichtsbloecke-bericht.json",
        );
      }
    },
  });
  const download = useMutation({
    mutationFn: ({
      id,
      version,
      name,
    }: {
      id: string;
      version: string;
      name: string;
    }) => saveDownload(id, name, version),
  });
  const busy =
    read.isPending ||
    supplement.isPending ||
    review.isPending ||
    commit.isPending ||
    attach.isPending;
  const preview = review.data;
  const resetReview = () => {
    setConfirmed(false);
    review.reset();
    commit.reset();
    attach.reset();
  };
  const labels = {
    new: text("Neuer Entwurf", "New draft"),
    unchanged: text("Bereits erfasst", "Already recorded"),
    changed: text("Abweichung prüfen", "Review differences"),
    review_existing: text(
      "Bestehenden Auftrag prüfen",
      "Review matching assignment",
    ),
  };
  const documents = new Set(
    [
      ...(source?.payload.jobs ?? []),
      ...(source?.payload.internal_schedule ?? []),
    ].flatMap((job) => job.documents?.map(({ sha256 }) => sha256) ?? []),
  );
  return (
    <div className="section-stack">
      <Button asChild variant="ghost">
        <Link to="/admin/assignments">
          {text("Zur Auftragsübersicht", "Back to assignment overview")}
        </Link>
      </Button>
      <section
        className="panel section-stack"
        aria-labelledby={`${inputId}-heading`}
      >
        <h2 id={`${inputId}-heading`}>
          {text("Unterrichtsblöcke importieren", "Import teaching blocks")}
        </h2>
        <p>
          {text(
            "Prüfe das Paket zuerst. Der bestätigte Import legt ausschließlich Entwürfe an und übernimmt die interne Planung getrennt.",
            "Review the package first. Confirmation creates drafts and saves internal planning separately.",
          )}
        </p>
        <div>
          <Button
            type="button"
            variant="secondary"
            onClick={() => exportJson.mutate("template")}
          >
            {text("JSON-Vorlage herunterladen", "Download JSON template")}
          </Button>
          <p className="muted">
            {text(
              "Ersetze die fiktiven Beispieldaten, vergib eindeutige Quellschlüssel (source_key) und aktualisiere die Summen. Die Vorlage ist für Unterrichtstermine 2027 in der Zeitzone Europe/Berlin vorgesehen.",
              "Replace the fictional example data, give each new block a unique source_key and update the totals. This template is for 2027 teaching sessions in the Europe/Berlin time zone.",
            )}
          </p>
        </div>
        {companies.isPending && <Loading />}
        {exportJson.isError && (
          <Notice kind="error">
            {text(
              "JSON-Download fehlgeschlagen. Prüfe die Download-Einstellungen des Browsers.",
              "JSON download failed. Check your browser download settings.",
            )}{" "}
            (TB-EXPORT)
          </Notice>
        )}
        {companies.isError && (
          <ErrorState retry={() => void companies.refetch()} />
        )}
        {companies.isSuccess && (
          <Field
            id={`${inputId}-company`}
            label={text("Unternehmen", "Company")}
          >
            <select
              value={organisation}
              disabled={busy}
              onChange={(event) => {
                setOrganisation(event.target.value);
                setShowPlanning(false);
                resetReview();
              }}
            >
              <option value="">
                {text("Unternehmen auswählen", "Choose a company")}
              </option>
              {companies.data
                .filter(({ archived_at }) => !archived_at)
                .map(({ id, name }) => (
                  <option key={id} value={id}>
                    {name}
                  </option>
                ))}
            </select>
          </Field>
        )}
        <Field
          id={`${inputId}-package`}
          label={text(
            "Portalpaket (JSON oder ZIP)",
            "Portal package (JSON or ZIP)",
          )}
        >
          <input
            type="file"
            accept=".json,.zip"
            disabled={busy}
            onChange={(event) => {
              const file = event.target.files?.[0];
              setSource(null);
              supplement.reset();
              resetReview();
              read.reset();
              if (file) read.mutate(file);
            }}
          />
        </Field>
        {read.isError && (
          <Notice kind="error">{packageFailure(read.error, de)}</Notice>
        )}
        {source && (
          <>
            <div>
              <Button
                type="button"
                variant="secondary"
                onClick={() => exportJson.mutate("manifest")}
              >
                {text(
                  "Geprüfte Quelldatei als JSON exportieren",
                  "Export validated source JSON",
                )}
              </Button>
              <p className="muted">
                {text(
                  "Enthält die ursprüngliche Planung und interne Beträge. Für den erneuten Import die PDFs separat aufbewahren.",
                  "Includes the original plan and internal amounts. Keep the PDFs separately for reimport.",
                )}
              </p>
            </div>
            <Field
              id={`${inputId}-pdf`}
              label={text(
                "Building Blocks ergänzen (PDF)",
                "Add Building Blocks (PDF)",
              )}
              hint={text(
                "Bei einer JSON-Datei verwendet der Import passende geprüfte PDFs aus deinen persönlichen Dateien. Fehlende PDFs kannst du aus dem Ordner Building Blocks auswählen.",
                "A JSON import reuses matching verified PDFs from your personal files. Select any missing PDFs from the Building Blocks folder.",
              )}
            >
              <input
                type="file"
                accept=".pdf"
                multiple
                disabled={busy}
                onChange={(event) =>
                  supplement.mutate(Array.from(event.target.files ?? []))
                }
              />
            </Field>
            <p>
              {text(
                `${source.files.size} von ${documents.size} eindeutigen PDFs aus der Dateiauswahl verifiziert.`,
                `${source.files.size} of ${documents.size} distinct PDFs verified from the selected files.`,
              )}
            </p>
            {supplement.isError && (
              <Notice kind="error">
                {text(
                  "Mindestens eine Datei passt nicht zum Manifest.",
                  "At least one document did not match the manifest.",
                )}
              </Notice>
            )}
          </>
        )}
        <Button
          type="button"
          disabled={!source || !organisation || !online || busy}
          onClick={() => {
            resetReview();
            review.mutate();
          }}
        >
          {text("Importvorschau prüfen", "Review import preview")}
        </Button>
        {review.isError && (
          <Notice kind="error">
            {text(
              "Der Server hat die Vorschau abgelehnt. Prüfe Unternehmen und Paket.",
              "The server rejected the preview. Check the company and package.",
            )}
            <TransferDiagnostic error={review.error} stage="preview" />
          </Notice>
        )}
        {preview && source && (
          <div className="section-stack">
            <h3>{text("Importvorschau", "Import preview")}</h3>
            <p>
              {text(
                `${preview.blocks.length} Unterrichtsblöcke, ${preview.blocks.reduce((sum, item) => sum + item.session_count, 0)} Termine und ${preview.internal_rows} interne Planzeilen.`,
                `${preview.blocks.length} teaching blocks, ${preview.blocks.reduce((sum, item) => sum + item.session_count, 0)} sessions and ${preview.internal_rows} internal planning rows.`,
              )}
            </p>
            <ul>
              {preview.blocks.map((row) => {
                const job = source.payload.jobs.find(
                  (job) => job.external_id === row.external_id,
                );
                return (
                  <li key={row.external_id}>
                    <strong>{job?.title ?? row.external_id}</strong>
                    {" · "}
                    {labels[row.decision]}
                    {" · "}
                    {row.session_count} {text("Termine", "sessions")}
                    {row.provisional &&
                      ` · ${text("Unter Vorbehalt", "Provisional")}`}
                    {row.review_warning === "parallel_candidates" && (
                      <p>
                        {text(
                          "Parallele Termine im Bestand prüfen. Dieser Block bleibt separat.",
                          "Check matching dates in the existing records. This block remains separate.",
                        )}
                      </p>
                    )}
                    {row.job_id && (
                      <>
                        {" "}
                        ·{" "}
                        <Link to={`/jobs/${encodeURIComponent(row.job_id)}`}>
                          {text("Auftrag öffnen", "Open assignment")}
                        </Link>
                      </>
                    )}
                    {!!row.changed_fields?.length && (
                      <p>
                        {text("Geänderte Quellfelder", "Changed source fields")}
                        :{" "}
                        {row.changed_fields
                          .map((field) => trainingBlockReviewLabel(field, de))
                          .join(", ")}
                      </p>
                    )}
                    {!!job?.review_flags?.length && (
                      <ul>
                        {job.review_flags.map((flag) => (
                          <li key={flag}>
                            {trainingBlockReviewLabel(flag, de)}
                          </li>
                        ))}
                      </ul>
                    )}
                  </li>
                );
              })}
            </ul>
            <label className="checkbox-label">
              <input
                type="checkbox"
                checked={confirmed}
                disabled={busy}
                onChange={(event) => setConfirmed(event.target.checked)}
              />
              <span>
                {text(
                  "Ich bestätige den Import neuer Entwürfe und der internen Planung für das ausgewählte Unternehmen.",
                  "I confirm the import of new drafts and internal planning for the selected company.",
                )}
              </span>
            </label>
            <Button
              type="button"
              disabled={!confirmed || busy || !online}
              onClick={() => commit.mutate()}
            >
              {text("Import bestätigen", "Confirm import")}
            </Button>
          </div>
        )}
        {busy && <Loading />}
        {commit.isError && (
          <Notice kind="error">
            {text(
              "Import fehlgeschlagen. Prüfe eine neue Vorschau, bevor du es erneut versuchst.",
              "The import failed. Review a new preview before trying again.",
            )}
            <TransferDiagnostic error={commit.error} stage="import" />
          </Notice>
        )}
        {commit.isSuccess && (
          <>
            <Notice>
              {text(
                `${commit.data.imported} neue Entwürfe wurden angelegt.`,
                `${commit.data.imported} new drafts were created.`,
              )}
            </Notice>
            {documents.size > 0 && (
              <Button
                type="button"
                variant="secondary"
                disabled={busy || !online}
                onClick={() => attach.mutate()}
              >
                {text(
                  "Geprüfte PDFs privat übernehmen",
                  "Attach verified PDFs privately",
                )}
              </Button>
            )}
          </>
        )}
        {attach.isSuccess && attach.data === 0 && (
          <Notice>
            {text(
              "Die geprüften PDFs sind für berechtigte Verwaltungskonten verknüpft.",
              "Verified PDFs are linked for authorised management accounts.",
            )}
          </Notice>
        )}
        {attach.isSuccess && attach.data > 0 && (
          <Notice>
            {text(
              `${attach.data} PDFs fehlen noch. Wähle die passenden Dateien aus und verknüpfe sie erneut.`,
              `${attach.data} PDFs are still missing. Select the matching files and retry the attachment.`,
            )}
          </Notice>
        )}
        {attach.isError && (
          <Notice kind="error">
            {text(
              "Mindestens eine Dateiverknüpfung ist noch offen. Du kannst dieselben Dateien erneut übernehmen.",
              "At least one attachment is still pending. You can retry with the same files.",
            )}
          </Notice>
        )}
      </section>
      {organisation && (
        <section className="panel section-stack">
          <h2>{text("Importierte Aufträge", "Imported assignments")}</h2>
          {imports.isSuccess && imports.data.length > 0 && (
            <div>
              <Button
                type="button"
                variant="secondary"
                onClick={() => exportJson.mutate("report")}
              >
                {text(
                  "Auftragsbericht als JSON exportieren",
                  "Export assignment report as JSON",
                )}
              </Button>
              <p className="muted">
                {text(
                  "Gespeicherte Aufträge dieses Unternehmens. Für einen erneuten Import brauchst du die ursprüngliche Quelldatei.",
                  "Saved assignments for this company. Reimport requires the original source file.",
                )}
              </p>
            </div>
          )}
          {imports.isPending && <Loading />}
          {imports.isError && (
            <ErrorState retry={() => void imports.refetch()} />
          )}
          {imports.isSuccess &&
            (imports.data.length === 0 ? (
              <p>
                {text(
                  "Für dieses Unternehmen liegen keine importierten Aufträge vor.",
                  "There are no imported assignments for this company.",
                )}
              </p>
            ) : (
              <ul>
                {imports.data.map((item) => (
                  <li key={item.job_id}>
                    <Link to={`/jobs/${encodeURIComponent(item.job_id)}`}>
                      {[item.code, item.title].filter(Boolean).join(" · ")}
                    </Link>
                    {item.department &&
                      ` · ${trainingBlockDepartment(item.department, de)}`}
                    {" · "}
                    {t(item.status)}
                    {" · "}
                    {item.session_count} {text("Tage", "days")}
                    {" · "}
                    {dateTimeRange(
                      item.starts_at,
                      item.ends_at,
                      i18n.language,
                      berlin,
                    )}
                    {item.provisional &&
                      ` · ${text("Unter Vorbehalt", "Provisional")}`}
                  </li>
                ))}
              </ul>
            ))}
          <Button
            variant="secondary"
            type="button"
            onClick={() => setShowPlanning((visible) => !visible)}
            aria-expanded={showPlanning}
          >
            {text("Interne Planung", "Internal planning")}
          </Button>
          {showPlanning && (
            <>
              {schedule.isPending && <Loading />}
              {schedule.isError && (
                <ErrorState retry={() => void schedule.refetch()} />
              )}
              {schedule.isSuccess && (
                <>
                  <p>
                    {text(
                      `${schedule.data.length} interne Planzeilen`,
                      `${schedule.data.length} internal planning rows`,
                    )}
                  </p>
                  <ul>
                    {schedule.data.map((row) => (
                      <li key={row.external_id}>
                        <strong>
                          {[row.code, row.title].filter(Boolean).join(" · ")}
                        </strong>
                        {" · "}
                        {row.role}
                        {" · "}
                        {row.first_date}
                        {" – "}
                        {row.last_date}
                        {" · "}
                        {row.sessions.length} {text("Tage", "days")}
                        {row.provisional_code && (
                          <p>
                            {text("Vorläufiges Kürzel", "Provisional code")}:{" "}
                            {row.provisional_code}
                          </p>
                        )}
                        {row.source_gap && <p>{row.source_gap}</p>}
                        {(row.documents ?? []).map((document) => {
                          const id = document.document_id;
                          const version = document.document_version_id;
                          return id && version ? (
                            <Button
                              key={document.sha256 ?? document.name}
                              type="button"
                              variant="secondary"
                              disabled={!online || download.isPending}
                              onClick={() =>
                                download.mutate({
                                  id,
                                  version,
                                  name: document.name,
                                })
                              }
                            >
                              {document.name}
                            </Button>
                          ) : (
                            <p key={document.sha256 ?? document.name}>
                              {document.name} ·{" "}
                              {text(
                                "Datei noch nicht verknüpft",
                                "File is not linked yet",
                              )}
                            </p>
                          );
                        })}
                      </li>
                    ))}
                  </ul>
                  {download.isError && (
                    <Notice kind="error">
                      {text(
                        "Das interne Dokument konnte nicht geladen werden.",
                        "The internal document could not be downloaded.",
                      )}
                    </Notice>
                  )}
                </>
              )}
            </>
          )}
        </section>
      )}
    </div>
  );
}
