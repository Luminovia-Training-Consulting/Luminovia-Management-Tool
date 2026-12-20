/** Shows and commits the same register preview for CSV and XLSX worksheet inputs. */
import { ImportJsonButton } from "./import-json-button";
import { TableJsonError } from "../../components/table-json";
import { TransferDiagnostic } from "../../components/transfer-diagnostic";
import { useId, useMemo, useState } from "react";
import { useMutation } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "../../components/ui/button";
import { Field, Notice } from "../../components/common";
import { saveBlob } from "../../lib/blob-download";
import { dateTime } from "../../lib/dates";
import { useOnline } from "../../lib/online";
import { saveAttendanceBatch, type AttendanceRegister } from "./attendance-api";
import type { AttendanceImportRow } from "./attendance-schema";
import {
  AttendanceImportError,
  attendanceCsvTemplate,
  maxAttendanceImportRows,
  attendanceJson,
  readAttendanceJson,
  readAttendanceCsv,
} from "./attendance-import";

/** Bind the confirmed preview to the selected course and session in one request. */
type AttendanceImportRequest = {
  p_run_id: string;
  p_session_id: string;
  p_rows: AttendanceImportRow[];
};

/** Keep workbook bytes local and submit only confirmed, versioned register rows online. */
export function AttendanceImportPanel({
  run,
  register,
  refreshRegister,
}: {
  run: string;
  register: Pick<
    AttendanceRegister,
    "session_id" | "starts_at" | "ends_at" | "time_zone" | "rows"
  >;
  refreshRegister: () => Promise<unknown>;
}) {
  const { t, i18n } = useTranslation("learning");
  const { rows, time_zone: timeZone } = register;
  const id = useId();
  const online = useOnline();
  const [preview, setPreview] = useState<AttendanceImportRequest["p_rows"]>();
  const [failure, setFailure] = useState<{ row: number; error: unknown }>();
  const [reading, setReading] = useState(false);
  const [writing, setWriting] = useState(false);
  const [templateFailed, setTemplateFailed] = useState(false);
  const [page, setPage] = useState(0);
  const pages = Math.ceil(rows.length / maxAttendanceImportRows);
  const currentPage = Math.min(page, Math.max(pages - 1, 0));
  const pageRows = useMemo(
    () =>
      rows.slice(
        currentPage * maxAttendanceImportRows,
        (currentPage + 1) * maxAttendanceImportRows,
      ),
    [rows, currentPage],
  );
  const templateHref = useMemo(
    () =>
      "data:text/csv;charset=utf-8," +
      encodeURIComponent(attendanceCsvTemplate(pageRows)),
    [pageRows],
  );
  // The register can refresh while a workbook is being parsed or reviewed.
  // Never apply an old preview to a revised or removed participant.
  const roster = useMemo(
    () => preview && new Map(rows.map((row) => [row.user_id, row])),
    [preview, rows],
  );
  const stale = preview?.some(
    (entry) => roster?.get(entry.user_id)?.version !== entry.expected_version,
  );

  async function downloadWorkbook() {
    setWriting(true);
    setTemplateFailed(false);
    try {
      const { attendanceXlsxTemplate } = await import("./attendance-xlsx");
      saveBlob(await attendanceXlsxTemplate(pageRows), "attendance.xlsx");
    } catch {
      setTemplateFailed(true);
    } finally {
      setWriting(false);
    }
  }
  const save = useMutation({
    mutationFn: (confirmed: AttendanceImportRequest) =>
      saveAttendanceBatch(
        confirmed.p_run_id,
        confirmed.p_session_id,
        confirmed.p_rows,
      ),
    onSettled: async () => {
      setPreview(undefined);
      await refreshRegister();
    },
  });

  /** Defer the archive reader until someone selects XLSX. */
  async function prepare(file: File | undefined) {
    setPreview(undefined);
    setFailure(undefined);
    save.reset();
    if (!file) return;
    setReading(true);
    try {
      if (file.name.toLowerCase().endsWith(".json")) {
        setPreview(await readAttendanceJson(file, run, register));
      } else if (file.name.toLowerCase().endsWith(".xlsx")) {
        const workbook = await import("./attendance-xlsx");
        setPreview(await workbook.readAttendanceXlsx(file, rows, register));
      } else {
        setPreview(await readAttendanceCsv(file, rows, register));
      }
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

  return (
    <details className="attendance-import">
      <summary>{t("attendanceImport")}</summary>
      <p>{t("attendanceImportHelp")}</p>
      {pages > 1 && (
        <Field id={id + "-page"} label={t("attendanceExportRange")}>
          <select
            id={id + "-page"}
            value={currentPage}
            disabled={reading || writing || save.isPending}
            onChange={(event) => setPage(Number(event.currentTarget.value))}
          >
            {Array.from({ length: pages }, (_, index) => (
              <option key={index} value={index}>
                {1 + index * maxAttendanceImportRows}–
                {Math.min(rows.length, (index + 1) * maxAttendanceImportRows)}
              </option>
            ))}
          </select>
        </Field>
      )}
      <div className="learning-action-row">
        <Button asChild variant="secondary">
          <a download="attendance.csv" href={templateHref}>
            {t("attendanceImportTemplate")}
          </a>
        </Button>
        <Button
          type="button"
          variant="secondary"
          disabled={writing}
          onClick={() => void downloadWorkbook()}
        >
          {t("attendanceXlsxTemplate")}
        </Button>
        <ImportJsonButton
          disabled={reading || writing || save.isPending || !rows.length}
          filename={
            "attendance-" + register.session_id + "-" + (currentPage + 1)
          }
          blob={() => attendanceJson(run, { ...register, rows: pageRows })}
        />
      </div>
      {templateFailed && (
        <Notice kind="error">{t("attendanceXlsxTemplateFailed")}</Notice>
      )}
      <Field id={id} label={t("attendanceImportFile")}>
        <input
          id={id}
          type="file"
          accept=".csv,.xlsx,.json,text/csv,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
          disabled={!online || reading || save.isPending}
          onChange={(event) => {
            const file = event.currentTarget.files?.[0];
            event.currentTarget.value = "";
            void prepare(file);
          }}
        />
      </Field>
      <details>
        <summary>{t("attendanceImportFormat")}</summary>
        <ul className="space-y-2">
          <li>{t("attendanceImportFormatColumns")}</li>
          <li>{t("attendanceImportFormatStatuses")}</li>
          <li>{t("attendanceImportFormatTime")}</li>
        </ul>
      </details>
      {failure && (
        <Notice kind="error">
          {t("attendanceImportInvalid", { row: failure.row })}
          {failure.error instanceof TableJsonError && failure.error.column && (
            <code>{failure.error.column}</code>
          )}
          <TransferDiagnostic error={failure.error} stage="preview" />
        </Notice>
      )}
      {stale && !save.isPending && (
        <Notice kind="error">{t("attendanceImportChanged")}</Notice>
      )}
      {preview?.length === 0 && (
        <p role="status">{t("attendanceJsonUnchanged")}</p>
      )}
      {preview && preview.length > 0 && roster && !stale && (
        <>
          <p>
            {t("attendanceImportSession", {
              date: dateTime(register.starts_at, i18n.language, timeZone),
              zone: timeZone,
            })}
          </p>
          <ul>
            {preview.map((entry) => (
              <li key={entry.user_id}>
                {roster.get(entry.user_id)?.name.trim() ||
                  t("attendanceUnnamedParticipant")}{" "}
                · <code>{entry.user_id}</code> ·{" "}
                {t(`attendance${entry.status}`)}
                {entry.arrival_at && <> · {entry.arrival_at}</>}
                {entry.departure_at && <> – {entry.departure_at}</>}
                {entry.note && <p className="preserve-text">{entry.note}</p>}
                {entry.reason && (
                  <p className="preserve-text">{entry.reason}</p>
                )}
              </li>
            ))}
          </ul>
          <ImportJsonButton
            preview
            disabled={save.isPending || save.isError}
            filename={"attendance-" + register.session_id + "-preview"}
            blob={() => attendanceJson(run, register, preview)}
          />
          <Button
            type="button"
            disabled={!online || save.isPending || save.isError}
            onClick={() =>
              save.mutate({
                p_run_id: run,
                p_session_id: register.session_id,
                p_rows: preview,
              })
            }
          >
            {t("attendanceImportConfirm", { count: preview.length })}
          </Button>
        </>
      )}
      {save.isSuccess && (
        <Notice>{t("attendanceImportSaved", { count: save.data })}</Notice>
      )}
      {save.isError && (
        <Notice kind="error">
          {t(
            "code" in save.error && save.error.code === "PT409"
              ? "attendanceImportChanged"
              : "attendanceImportFailed",
          )}
          <TransferDiagnostic error={save.error} stage="apply" />
        </Notice>
      )}
    </details>
  );
}
