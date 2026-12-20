/** Review spreadsheet rows and keep confirmed entries and retry receipts bound to one session. */
import { useEffect, useId, useRef, useState } from "react";
import type { Session } from "@supabase/supabase-js";
import { useTranslation } from "react-i18next";
import { saveBlob } from "../lib/blob-download";
import { downloadCsv } from "../lib/csv";
import { useOnline } from "../lib/online";
import { db } from "../lib/supabase";
import { useAuth } from "../features/auth/auth-context";
import { matchesNativeSession } from "../features/auth/session-cache-boundary";
import {
  AttendanceImportError,
  maxAttendanceImportRows,
  readSpreadsheetCsv,
} from "../features/learning/attendance-import";
import { Field, Notice } from "./common";
import { Button } from "./ui/button";
import { Dialog } from "./ui/dialog";
import { SessionScroll } from "./session-scroll";
import { readTableJson, tableJsonBlob, TableJsonError } from "./table-json";
import { TransferDiagnostic } from "./transfer-diagnostic";
import "./table-import.css";

function rejectionCode(cause: unknown) {
  return cause && typeof cause === "object" && "code" in cause
    ? cause.code
    : null;
}

function definitivelyRejected(cause: unknown) {
  const code = rejectionCode(cause);
  return typeof code === "string" && /^(22|23)\d{3}$/.test(code);
}

function saveFailureReason(cause: unknown, de: boolean) {
  const code = rejectionCode(cause);
  if (code === "42501")
    return de ? "Berechtigung fehlt." : "Permission required.";
  if (code === "PT409")
    return de
      ? "Die Importkennung wurde bereits für andere Daten verwendet."
      : "The import key was already used for different data.";
  if (definitivelyRejected(cause))
    return de
      ? "Die Daten wurden abgelehnt."
      : "The server rejected the row data.";
  return de
    ? "Der Server hat den Vorgang nicht bestätigt."
    : "The server did not confirm the operation.";
}

/** A temporarily unavailable Auth client does not prove that the reviewer changed. */
async function readImportSession(initial: Session | null) {
  if (!initial) return { state: "changed" } as const;
  try {
    const { data, error } = await db().auth.getSession();
    if (error) return { state: "unavailable" } as const;
    if (!data.session || !matchesNativeSession(initial, data.session))
      return { state: "changed" } as const;
    return { state: "current", session: data.session } as const;
  } catch {
    return { state: "unavailable" } as const;
  }
}

type ImportReceipt = { created: number; skipped: number };

/** Save handlers receive the checked native bearer for the scoped write. */
export function TableImport<T>({
  label,
  filename,
  description,
  inDialog = false,
  columns,
  example,
  currentRows,
  parse,
  save,
  saveBatch,
  refresh,
}: {
  label: string;
  filename: string;
  description?: string;
  inDialog?: boolean;
  columns: readonly string[];
  example: readonly string[];
  currentRows?: readonly (readonly string[])[];
  parse: (values: Record<string, string>) => T;
  refresh: () => Promise<unknown>;
} & (
  | {
      save: (row: T, key: string, accessToken: string) => Promise<unknown>;
      saveBatch?: never;
    }
  | {
      save?: never;
      saveBatch: (rows: T[], accessToken: string) => Promise<ImportReceipt>;
    }
)) {
  const { i18n } = useTranslation();
  const de = i18n.language.startsWith("de");
  const online = useOnline();
  const { session } = useAuth();
  const active = useRef(true);
  const reviewSession = useRef<Session | null>(null);
  useEffect(() => {
    active.current = true;
    return () => {
      active.current = false;
    };
  }, []);
  const id = useId();
  const [rows, setRows] = useState<
    {
      number: number;
      cells: string[];
      parsed: { valid: true; value: T } | { valid: false };
      key: string;
    }[]
  >([]);
  const [status, setStatus] = useState("");
  const [error, setError] = useState(false);
  const [diagnostic, setDiagnostic] =
    useState<Parameters<typeof TransferDiagnostic>[0]>();
  const [completed, setCompleted] = useState(0);
  const [failed, setFailed] = useState<{
    number: number;
    editable: boolean;
  } | null>(null);
  const [batchFailure, setBatchFailure] = useState<
    "rejected" | "unconfirmed" | null
  >(null);
  const [batchReceipt, setBatchReceipt] = useState<ImportReceipt | null>(null);
  const [verificationPending, setVerificationPending] = useState(false);
  const [repairable, setRepairable] = useState<Set<number>>(new Set());
  const firstInvalid = rows.find((row) => !row.parsed.valid);
  const checkingOnly =
    verificationPending && (batchReceipt !== null || completed === rows.length);
  // An unconfirmed write may have succeeded. Moving it to a new workbook
  // would assign a new key and could create a second record on re-import.
  const portableRows = failed
    ? rows.slice(completed + (failed.editable ? 0 : 1))
    : [];

  function parseCells(cells: string[]): (typeof rows)[number]["parsed"] {
    try {
      return {
        valid: true,
        value: parse(
          Object.fromEntries(
            columns.map((name, index) => [name, cells[index]]),
          ),
        ),
      };
    } catch {
      return { valid: false };
    }
  }

  function parsedValue(row: (typeof rows)[number]): T {
    if (!row.parsed.valid) throw new Error("The import row must be corrected");
    return row.parsed.value;
  }

  function correctCell(number: number, column: number, value: string) {
    const nextKey = crypto.randomUUID();
    setRepairable((previous) => new Set(previous).add(number));
    setRows((current) =>
      current.map((row) => {
        if (row.number !== number) return row;
        const cells = row.cells.map((cell, index) =>
          index === column ? value : cell,
        );
        return { ...row, cells, key: nextKey, parsed: parseCells(cells) };
      }),
    );
  }
  const [operation, setOperation] = useState<
    "import" | "workbook" | "preview" | null
  >(null);
  const [offset, setOffset] = useState(0);
  const start = currentRows && offset < currentRows.length ? offset : 0;
  const busy = operation !== null;
  const [open, setOpen] = useState(false);
  const [trigger, setTrigger] = useState<HTMLButtonElement | null>(null);

  async function prepare(file: File) {
    setDiagnostic(undefined);
    reviewSession.current = session;
    setOperation("preview");
    setRows([]);
    setCompleted(0);
    setFailed(null);
    setBatchFailure(null);
    setBatchReceipt(null);
    setVerificationPending(false);
    setRepairable(new Set());
    setStatus("");
    setError(false);
    let row = 1;
    try {
      const records = file.name.toLowerCase().endsWith(".json")
        ? await readTableJson(file, columns)
        : file.name.toLowerCase().endsWith(".xlsx")
          ? await (
              await import("../features/learning/attendance-xlsx")
            ).readSpreadsheetXlsx(file, columns)
          : await readSpreadsheetCsv(file, columns);
      if (!active.current) return;
      if (!records.length) throw new AttendanceImportError(2);
      setRows(
        records.map(({ rowNumber, columns: cells }) => {
          row = rowNumber;
          return {
            number: rowNumber,
            key: crypto.randomUUID(),
            cells,
            parsed: parseCells(cells),
          };
        }),
      );
    } catch (cause) {
      if (!active.current) return;
      if (cause instanceof AttendanceImportError) row = cause.row;
      if (cause instanceof TableJsonError) row = cause.row;
      setDiagnostic({ error: cause, stage: "preview" });
      setError(true);
      if (cause instanceof SyntaxError) {
        setStatus(
          de
            ? "Die JSON-Datei ist nicht lesbar."
            : "Could not parse the JSON file.",
        );
        return;
      }
      if (cause instanceof TableJsonError && cause.code === "JSON_SIZE") {
        setStatus(
          de
            ? "Die JSON-Datei darf höchstens 1 MiB groß sein."
            : "The JSON file must be at most 1 MiB.",
        );
        return;
      }
      const field =
        cause instanceof TableJsonError && cause.column
          ? " · " + cause.column
          : "";
      setStatus(
        de
          ? `Bitte Format und Zeile ${row} prüfen.${field}`
          : `Check the file format and row ${row}.${field}`,
      );
    } finally {
      if (active.current) setOperation(null);
    }
  }

  function retireReview() {
    setDiagnostic({ error: new Error("account_changed"), stage: "read" });
    reviewSession.current = null;
    setRows([]);
    setCompleted(0);
    setFailed(null);
    setBatchFailure(null);
    setBatchReceipt(null);
    setVerificationPending(false);
    setRepairable(new Set());
    setError(true);
    setStatus(
      de
        ? "Die Sitzung hat sich geändert. Wähle die Datei für eine neue Prüfung erneut aus."
        : "The session changed. Select the file again to review it.",
    );
  }

  async function checkReview(initial: Session | null) {
    if (!active.current) return null;
    const result = await readImportSession(initial);
    if (!active.current) return null;
    if (result.state === "current") return result.session;
    if (result.state === "changed") retireReview();
    else {
      setVerificationPending(true);
      setError(true);
      setStatus(
        de
          ? "Die Sitzung konnte vorübergehend nicht geprüft werden. Deine Vorschau und der bisherige Fortschritt bleiben erhalten. Versuche es erneut."
          : "The session could not be verified right now. Your preview and progress are retained. Try again.",
      );
    }
    return null;
  }

  // Never create a new import identity for confirmed or uncertain writes.
  const exportRows =
    batchFailure === "unconfirmed" || batchReceipt || verificationPending
      ? []
      : failed
        ? portableRows
        : rows.slice(completed);
  async function downloadJson(source: "template" | "pending" | "current") {
    const initial = reviewSession.current;
    setOperation("workbook");
    setDiagnostic(undefined);
    try {
      if (
        source === "pending" &&
        (!exportRows.length || !(await checkReview(initial)))
      )
        return;
      if (
        source === "current" &&
        (await readImportSession(session)).state !== "current"
      )
        throw new Error("account_changed");
      const blob = tableJsonBlob(
        columns,
        source === "template"
          ? [example]
          : source === "current"
            ? (currentRows?.slice(start, start + maxAttendanceImportRows) ?? [])
            : exportRows.map((row) => row.cells),
      );
      if (active.current)
        saveBlob(
          blob,
          filename +
            "-" +
            source +
            (source === "current" ? "-" + (start + 1) : "") +
            ".json",
        );
    } catch (cause) {
      if (!active.current) return;
      setDiagnostic({ error: cause, stage: "export" });
      setError(true);
      if (cause instanceof Error && cause.message === "account_changed") {
        setStatus(
          de
            ? "Sitzung nicht bestätigt. Öffne die Ansicht erneut."
            : "Session not verified. Reopen this view.",
        );
        return;
      }
      setStatus(
        de
          ? "JSON-Export fehlgeschlagen. Prüfe leere Zeilen, das Limit von 1 MiB und die Download-Einstellungen."
          : "JSON export failed. Check empty rows, the 1 MiB limit and download settings.",
      );
    } finally {
      if (active.current) setOperation(null);
    }
  }

  /** A literal workbook preserves text such as international telephone numbers. */
  async function downloadWorkbook(pendingRows = false) {
    const initial = reviewSession.current;
    setOperation("workbook");
    if (!pendingRows) {
      setError(false);
      setStatus("");
    }
    try {
      const { spreadsheetXlsxTemplate } =
        await import("../features/learning/attendance-xlsx");
      const values = pendingRows
        ? portableRows.map(({ cells }) => cells)
        : [example];
      const blob = await spreadsheetXlsxTemplate(columns, values);
      if (pendingRows && !(await checkReview(initial))) return;
      if (active.current)
        saveBlob(blob, `${filename}${pendingRows ? "-pending" : ""}.xlsx`);
    } catch (cause) {
      if (!active.current) return;
      setDiagnostic({ error: cause, stage: "export" });
      setError(true);
      setStatus(
        de
          ? "Die XLSX-Datei konnte nicht erstellt werden."
          : "Could not create the XLSX file.",
      );
    } finally {
      if (active.current) setOperation(null);
    }
  }

  /** Resume at the first unanswered receipt, or verify a known result without writing again. */
  async function confirm() {
    if (firstInvalid || !online || busy) return;
    const initial = reviewSession.current;
    setOperation("import");
    setDiagnostic(undefined);
    setStatus("");
    setError(false);
    setVerificationPending(false);
    let confirmed = completed;
    let verifiedForRefresh = false;
    try {
      if (saveBatch) {
        let outcome = batchReceipt;
        if (!outcome) {
          const checked = await checkReview(initial);
          if (!checked) return;
          outcome = await saveBatch(
            rows.map(parsedValue),
            checked.access_token,
          );
          if (!active.current) return;
          setBatchFailure(null);
          setBatchReceipt(outcome);
        }
        if (!(await checkReview(initial))) return;
        setRows([]);
        setBatchReceipt(null);
        setStatus(
          de
            ? `${outcome.created} angelegt, ${outcome.skipped} vorhandene übersprungen.`
            : `Created ${outcome.created}, skipped ${outcome.skipped} existing records.`,
        );
      } else {
        for (const row of rows.slice(confirmed)) {
          const checked = await checkReview(initial);
          if (!checked) return;
          await save(parsedValue(row), row.key, checked.access_token);
          if (!active.current) return;
          setFailed(null);
          setCompleted(++confirmed);
        }
        if (!(await checkReview(initial))) return;
        setStatus(
          de
            ? `${confirmed} Einträge angelegt.`
            : `Created ${confirmed} records.`,
        );
      }
      verifiedForRefresh = true;
    } catch (cause) {
      if (!active.current) return;
      const rejected = definitivelyRejected(cause);
      // Record the uncertain write before checking Auth. A transient Auth
      // failure must not make this row exportable or change its retry key.
      setDiagnostic({ error: cause, stage: "apply" });
      if (saveBatch) setBatchFailure(rejected ? "rejected" : "unconfirmed");
      else setFailed({ number: rows[confirmed].number, editable: rejected });
      if (!(await checkReview(initial))) return;
      verifiedForRefresh = true;
      setError(true);
      if (saveBatch) {
        setStatus(
          de
            ? "Der Import wurde nicht bestätigt."
            : "The import was not confirmed.",
        );
      } else {
        const row = rows[confirmed].number;
        const reason = saveFailureReason(cause, de);
        setStatus(
          de
            ? `${confirmed} bestätigt. Zeile ${row} konnte nicht bestätigt werden. ${reason} Der nächste Versuch setzt dort fort.`
            : `${confirmed} confirmed. Row ${row} could not be confirmed. ${reason} Retrying resumes from that row.`,
        );
      }
    } finally {
      try {
        if (verifiedForRefresh && active.current) await refresh();
      } catch {
        if (active.current)
          setStatus((current) => {
            const note = de
              ? "Die Ansicht konnte nicht aktualisiert werden."
              : "The view could not be refreshed.";
            return current ? `${current} ${note}` : note;
          });
      }
      if (active.current) setOperation(null);
    }
  }

  const content = (
    <>
      <p>
        {de
          ? "Ersetze die Beispielzeile durch deine Daten und prüfe die Vorschau. Der Import legt neue Einträge an und stoppt bei einem Speicherfehler."
          : "Replace the example row with your data and review the preview. Import creates new records and stops if a save fails."}
      </p>
      <details>
        <summary>{de ? "Importvorlagen" : "Import templates"}</summary>
        <div className="page-actions">
          <Button
            variant="secondary"
            type="button"
            disabled={busy}
            onClick={() =>
              downloadCsv(`${filename}.csv`, [[...columns], [...example]])
            }
          >
            {de ? "CSV-Vorlage laden" : "Download CSV template"}
          </Button>
          <Button
            variant="secondary"
            type="button"
            disabled={busy}
            onClick={() => void downloadWorkbook()}
          >
            {de ? "XLSX-Vorlage laden" : "Download XLSX template"}
          </Button>
          <Button
            type="button"
            variant="secondary"
            disabled={busy}
            onClick={() => void downloadJson("template")}
          >
            {de ? "JSON-Vorlage laden" : "Download JSON template"}
          </Button>
        </div>
      </details>
      {!!currentRows?.length && (
        <div className="page-actions">
          {currentRows.length > maxAttendanceImportRows && (
            <select
              aria-label={de ? "Zeilen für den Export" : "Rows to export"}
              value={start}
              onChange={(event) => setOffset(Number(event.target.value))}
            >
              {Array.from(
                {
                  length: Math.ceil(
                    currentRows.length / maxAttendanceImportRows,
                  ),
                },
                (_, page) => {
                  const from = page * maxAttendanceImportRows;
                  return (
                    <option key={from} value={from}>
                      {from + 1}–
                      {Math.min(
                        from + maxAttendanceImportRows,
                        currentRows.length,
                      )}
                    </option>
                  );
                },
              )}
            </select>
          )}
          <Button
            type="button"
            disabled={busy || !online}
            variant="secondary"
            onClick={() => void downloadJson("current")}
          >
            {de
              ? "Aktive Vorlagen als JSON"
              : "Export active templates as JSON"}
          </Button>
        </div>
      )}
      <Field
        id={id}
        label={de ? "CSV-, XLSX- oder JSON-Datei" : "CSV, XLSX or JSON file"}
      >
        <input
          id={id}
          type="file"
          accept=".csv,.xlsx,.json"
          disabled={busy}
          onChange={(event) => {
            const file = event.currentTarget.files?.[0];
            event.currentTarget.value = "";
            if (file) void prepare(file);
          }}
        />
      </Field>
      {error && diagnostic && <TransferDiagnostic {...diagnostic} />}
      {operation && (
        <div className="import-progress" role="status">
          {operation === "workbook"
            ? de
              ? "XLSX-Datei wird erstellt …"
              : "Preparing workbook…"
            : operation === "preview"
              ? de
                ? "Datei wird geprüft …"
                : "Checking file…"
              : !saveBatch && rows.length > 0
                ? de
                  ? `Import · ${completed} von ${rows.length} bestätigt`
                  : `Import · ${completed} of ${rows.length} confirmed`
                : de
                  ? "Import wird geprüft …"
                  : "Checking import…"}
        </div>
      )}
      {rows.length > 0 && (
        <div className="import-review">
          <div className="import-review-header">
            <h3>{de ? "Vorschau" : "Preview"}</h3>
            {exportRows.length > 0 && (
              <Button
                type="button"
                variant="secondary"
                disabled={busy}
                onClick={() => void downloadJson("pending")}
              >
                {de ? "Offene Zeilen als JSON" : "Export pending rows as JSON"}
              </Button>
            )}
            {firstInvalid && (
              <Button
                type="button"
                variant="secondary"
                disabled={busy}
                onClick={() => {
                  const field = document.getElementById(
                    `${id}-row-${firstInvalid.number}-0`,
                  );
                  const details = field?.closest("details");
                  if (details) details.open = true;
                  field?.focus();
                }}
              >
                {de
                  ? `Zur fehlerhaften Zeile ${firstInvalid.number}`
                  : `Go to invalid row ${firstInvalid.number}`}
              </Button>
            )}
          </div>
          <SessionScroll label={de ? "Vorschau" : "Preview"}>
            <ul className="import-review-rows">
              {rows.map(({ number, cells, parsed: { valid } }, index) => (
                <li key={number}>
                  {number}: {cells.filter(Boolean).join(" · ")}
                  {!saveBatch && " · "}
                  {!saveBatch && (
                    <small className="muted">
                      {index < completed
                        ? de
                          ? "Gespeichert"
                          : "Saved"
                        : !valid ||
                            (failed?.number === number && failed.editable)
                          ? de
                            ? "Korrektur nötig"
                            : "Correction required"
                          : number === failed?.number
                            ? de
                              ? "Bestätigung fehlt"
                              : "Unconfirmed"
                            : de
                              ? "Offen"
                              : "Pending"}
                    </small>
                  )}
                  {index >= completed &&
                    batchFailure !== "unconfirmed" &&
                    (!valid ||
                      batchFailure === "rejected" ||
                      repairable.has(number) ||
                      (failed?.editable && failed.number === number)) &&
                    (failed?.number !== number || failed.editable) && (
                      <details open={!valid || repairable.has(number)}>
                        <summary id={`${id}-repair-${number}`}>
                          {de
                            ? `Zeile ${number} korrigieren`
                            : `Correct row ${number}`}
                        </summary>
                        <div
                          className="import-review-fields"
                          role="group"
                          aria-labelledby={`${id}-repair-${number}`}
                        >
                          {columns.map((column, field) => {
                            const fieldId = `${id}-row-${number}-${field}`;
                            return (
                              <Field key={column} id={fieldId} label={column}>
                                <input
                                  id={fieldId}
                                  type="text"
                                  value={cells[field]}
                                  disabled={busy}
                                  onChange={(event) =>
                                    correctCell(
                                      number,
                                      field,
                                      event.target.value,
                                    )
                                  }
                                />
                              </Field>
                            );
                          })}
                        </div>
                      </details>
                    )}
                </li>
              ))}
            </ul>
          </SessionScroll>
          <div className="import-review-actions">
            {portableRows.length > 0 && (
              <Button
                type="button"
                variant="secondary"
                disabled={busy}
                onClick={() => void downloadWorkbook(true)}
              >
                {de
                  ? "Nicht gespeicherte Zeilen als XLSX exportieren"
                  : "Export unsaved rows as XLSX"}
              </Button>
            )}
            {failed !== null && !failed.editable && (
              <p className="muted">
                {de
                  ? "Wiederhole die unbestätigte Zeile in dieser Vorschau. Der Export enthält nur sicher nicht gespeicherte Zeilen."
                  : "Retry the unconfirmed row in this preview. The export only contains rows known to be unsaved."}
              </p>
            )}
            {(completed < rows.length || checkingOnly) && (
              <Button
                type="button"
                disabled={!online || busy || !!firstInvalid}
                onClick={() => void confirm()}
              >
                {checkingOnly
                  ? de
                    ? "Importabschluss prüfen"
                    : "Verify import completion"
                  : failed || batchFailure || verificationPending
                    ? de
                      ? "Offene Zeilen erneut versuchen"
                      : "Retry pending rows"
                    : de
                      ? `${rows.length} Einträge anlegen`
                      : `Create ${rows.length} records`}
              </Button>
            )}
          </div>
        </div>
      )}
      {status && <Notice kind={error ? "error" : undefined}>{status}</Notice>}
    </>
  );

  if (inDialog)
    return (
      <>
        <Button
          type="button"
          variant="secondary"
          onClick={(event) => {
            setTrigger(event.currentTarget);
            setOpen(true);
          }}
        >
          {label}
        </Button>
        <Dialog
          open={open}
          onOpenChange={(next) => {
            if (!busy) setOpen(next);
          }}
          title={label}
          description={
            description ??
            (de
              ? "CSV-, XLSX- oder JSON-Datei prüfen und importieren."
              : "Review and import a CSV, XLSX or JSON file.")
          }
          returnFocusTo={trigger}
          closeDisabled={busy}
        >
          {content}
        </Dialog>
      </>
    );

  return (
    <details className="panel">
      <summary>{label}</summary>
      {content}
    </details>
  );
}
