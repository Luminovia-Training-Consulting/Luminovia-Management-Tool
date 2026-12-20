/** Shared review dialog for bounded spreadsheet grades and explicit draft replacement. */
import { ImportJsonButton } from "./import-json-button";
import { tableJsonBlob, TableJsonError } from "../../components/table-json";
import { TransferDiagnostic } from "../../components/transfer-diagnostic";
import { useId, useState } from "react";
import { useMutation } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Field, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { saveBlob } from "../../lib/blob-download";
import { csvText } from "../../lib/csv";
import { requireOnline } from "../../lib/online";
import { AttendanceImportError } from "./attendance-import";
import { maxExamGradeImportRows } from "./timed-exam-schema";
import "./exam-grade-import-i18n";

type GradeCells = (string | number | null)[];
function gradeJson(headers: readonly string[], rows: GradeCells[]) {
  return tableJsonBlob(
    headers,
    rows.map((row) => row.map((cell) => String(cell ?? ""))),
  );
}
type DraftGradeChange = {
  exportRow: GradeCells;
  id: string;
  name: string | null;
  before: string | null;
  after: string;
};

type Preview<Row> = { version: number; rows: Row[] };

type Props<Row> = {
  version: number;
  rosterSize: number;
  disabled: boolean;
  mode: "percentage" | "points" | "assignment";
  filePrefix: string;
  headers: readonly string[];
  templateRows: (
    start: number,
    end: number,
    includeScores?: boolean,
  ) => GradeCells[];
  read: (file: File) => Promise<Row[]>;
  isCurrent: (row: Row) => boolean;
  commit: (rows: Row[]) => Promise<number>;
  refresh: () => Promise<unknown>;
};

export function GradeImportDialog<Row extends DraftGradeChange>({
  version,
  rosterSize,
  disabled,
  mode,
  filePrefix,
  headers,
  templateRows,
  read,
  isCurrent,
  commit,
  refresh,
}: Props<Row>) {
  const { t } = useTranslation("examGradeImport");
  const title = t(mode === "assignment" ? "assignmentTitle" : "title");
  const id = useId();
  const [open, setOpen] = useState(false);
  const [page, setPage] = useState(0);
  const [preview, setPreview] = useState<Preview<Row>>();
  const [replace, setReplace] = useState(false);
  const [failure, setFailure] = useState<{ row: number; error: unknown }>();
  const [reading, setReading] = useState(false);
  const save = useMutation({
    mutationFn: async (reviewed: Preview<Row>) => {
      requireOnline();
      const count = await commit(reviewed.rows);
      if (count !== reviewed.rows.length)
        throw new Error("Unconfirmed exam grade import");
      return count;
    },
    onSuccess: async () => {
      setPreview(undefined);
      setReplace(false);
      await refresh();
    },
    onError: refresh,
  });
  const pages = Math.ceil(rosterSize / maxExamGradeImportRows);
  const selectedPage = Math.min(page, Math.max(0, pages - 1));
  const template = useMutation({
    mutationFn: async (format: "csv" | "xlsx") => {
      const start = selectedPage * maxExamGradeImportRows;
      const rows = templateRows(start, start + maxExamGradeImportRows);
      const data =
        format === "csv"
          ? new Blob([csvText([[...headers], ...rows])], {
              type: "text/csv;charset=utf-8",
            })
          : await (
              await import("./attendance-xlsx")
            ).spreadsheetXlsxTemplate(headers, rows);
      saveBlob(data, `${filePrefix}-v${version}-${selectedPage + 1}.${format}`);
    },
  });
  /** The captured version survives background refetch while reading the file. */
  async function prepare(file?: File) {
    setPreview(undefined);
    setFailure(undefined);
    setReplace(false);
    save.reset();
    if (!file) return;
    setReading(true);
    try {
      setPreview({
        version,
        rows: await read(file),
      });
    } catch (error) {
      setFailure({
        row:
          error instanceof AttendanceImportError ||
          error instanceof TableJsonError
            ? error.row
            : 1,
        error,
      });
    } finally {
      setReading(false);
    }
  }

  const replaced =
    preview?.rows.filter(({ before }) => before !== null).length ?? 0;
  const stale =
    preview &&
    (preview.version !== version ||
      preview.rows.some((row) => !isCurrent(row)));
  const conflict =
    typeof save.error === "object" &&
    save.error !== null &&
    "code" in save.error &&
    save.error.code === "PT409";
  const busy = reading || save.isPending || template.isPending;
  return (
    <>
      <Button
        type="button"
        variant="secondary"
        disabled={disabled || rosterSize === 0}
        onClick={() => setOpen(true)}
      >
        {title}
      </Button>
      <Dialog
        wide
        open={open}
        onOpenChange={(next) => {
          if (busy) return;
          setOpen(next);
          if (!next) void prepare();
        }}
        title={title}
        description={t(
          {
            percentage: "hint",
            points: "pointsHint",
            assignment: "assignmentHint",
          }[mode],
        )}
      >
        <div className="space-y-3">
          {pages > 1 && (
            <Field id={id + "-page"} label={t("templatePart")}>
              <select
                id={id + "-page"}
                value={selectedPage}
                disabled={busy}
                onChange={(event) => setPage(Number(event.currentTarget.value))}
              >
                {Array.from({ length: pages }, (_, index) => (
                  <option key={index} value={index}>
                    {t("part", { page: index + 1, pages })}
                  </option>
                ))}
              </select>
            </Field>
          )}
          <div className="form-actions">
            <Button
              type="button"
              variant="secondary"
              disabled={busy || disabled || rosterSize === 0}
              onClick={() => template.mutate("csv")}
            >
              {t("csv")}
            </Button>
            <Button
              type="button"
              variant="secondary"
              disabled={busy || disabled || rosterSize === 0}
              onClick={() => template.mutate("xlsx")}
            >
              {t("xlsx")}
            </Button>
            <ImportJsonButton
              disabled={busy || disabled || rosterSize === 0}
              filename={filePrefix + "-v" + version + "-" + (selectedPage + 1)}
              blob={() =>
                gradeJson(
                  headers,
                  templateRows(
                    selectedPage * maxExamGradeImportRows,
                    (selectedPage + 1) * maxExamGradeImportRows,
                    true,
                  ),
                )
              }
            />
          </div>
          {template.isError && (
            <Notice kind="error">{t("templateFailed")}</Notice>
          )}
          <Field id={id} label={t("file")}>
            <input
              id={id}
              type="file"
              accept=".csv,.xlsx,.json"
              disabled={busy || disabled || rosterSize === 0}
              onChange={(event) => {
                const file = event.currentTarget.files?.[0];
                event.currentTarget.value = "";
                void prepare(file);
              }}
            />
          </Field>
          {reading && <p role="status">{t("reading")}</p>}
          {failure && (
            <Notice kind="error">
              {t(mode === "assignment" ? "assignmentInvalid" : "invalid", {
                row: failure.row,
              })}
              {failure.error instanceof TableJsonError &&
                failure.error.column && <code>{failure.error.column}</code>}
              <TransferDiagnostic error={failure.error} stage="preview" />
            </Notice>
          )}
          {preview?.rows.length === 0 && <p role="status">{t("empty")}</p>}
          {Boolean(preview?.rows.length) && (
            <>
              <ul className="learning-resources" aria-label={t("preview")}>
                {preview?.rows.map((row) => (
                  <li key={row.id}>
                    <strong>{row.name ?? row.id}</strong>
                    <span>
                      {t("change", {
                        before: row.before ?? t("noScore"),
                        after: row.after,
                      })}
                    </span>
                  </li>
                ))}
              </ul>
              <ImportJsonButton
                preview
                disabled={busy || disabled || Boolean(stale) || conflict}
                filename={filePrefix + "-v" + version + "-preview"}
                blob={() =>
                  gradeJson(
                    headers,
                    preview?.rows.map((row) => row.exportRow) ?? [],
                  )
                }
              />
              {replaced > 0 && (
                <label className="checkbox-row">
                  <input
                    type="checkbox"
                    checked={replace}
                    disabled={busy || Boolean(stale)}
                    onChange={(event) =>
                      setReplace(event.currentTarget.checked)
                    }
                  />
                  {t("replace", { count: replaced })}
                </label>
              )}
              <Button
                type="button"
                disabled={
                  busy ||
                  disabled ||
                  Boolean(stale) ||
                  conflict ||
                  (replaced > 0 && !replace)
                }
                onClick={() => {
                  if (preview) save.mutate(preview);
                }}
              >
                {t(save.isPending ? "saving" : "confirm", {
                  count: preview?.rows.length,
                })}
              </Button>
            </>
          )}
          {(stale || conflict) && (
            <Notice kind="error">
              {t(mode === "assignment" ? "assignmentStale" : "stale")}
              <TransferDiagnostic
                error={save.error ?? { code: "LMS02" }}
                stage="apply"
              />
            </Notice>
          )}
          {save.isError && !stale && !conflict && (
            <Notice kind="error">
              {t("failed")}
              <TransferDiagnostic error={save.error} stage="apply" />
            </Notice>
          )}
          {save.isSuccess && (
            <Notice kind="success">{t("saved", { count: save.data })}</Notice>
          )}
        </div>
      </Dialog>
    </>
  );
}
