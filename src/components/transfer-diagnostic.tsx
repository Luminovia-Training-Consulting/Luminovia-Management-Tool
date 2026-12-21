import { useTranslation } from "react-i18next";
import { ZodError } from "zod";

const stages = {
  read: ["Lesen", "Read"],
  preview: ["Vorschau", "Preview"],
  apply: ["Speichern", "Save"],
  import: ["Import", "Import"],
  export: ["Export", "Export"],
};

const guidance: Record<string, [string, string]> = {
  JSON_ENCODING: ["Datei als UTF-8 speichern.", "Save the file as UTF-8."],
  JSON_ROWS: [
    "Erwartet wird eine Liste mit 1 bis 200 Zeilen.",
    "Expected an array of 1 to 200 rows.",
  ],
  JSON_COLUMNS: [
    "Verwende alle Spalten der Vorlage ohne zusätzliche Felder oder Leerzeilen.",
    "Use all template columns without extra fields or empty rows.",
  ],
  JSON_CELL: [
    "Zellwerte müssen Text sein. Setze auch Zahlen in doppelte Anführungszeichen.",
    "Use text values. Wrap numbers in double quotes too.",
  ],
  JSON_SYNTAX: [
    "Prüfe Anführungszeichen, Kommas und Klammern.",
    "Check quotes, commas and brackets.",
  ],
  HTTP_401: [
    "Melde dich erneut an und prüfe den Stand vor einem weiteren Versuch.",
    "Sign in again and check the current state before retrying.",
  ],
  HTTP_413: [
    "Verkleinere die Datei oder teile die Daten auf.",
    "Reduce the file size or split the data.",
  ],
  HTTP_429: [
    "Warte kurz, bevor du es erneut versuchst.",
    "Allow some time before retrying.",
  ],
  JSON_NETWORK_ERROR: [
    "Netzwerkverbindung prüfen und denselben Vorgang erneut versuchen.",
    "Check your network connection and retry the same operation.",
  ],
  JSON_REQUEST_TIMEOUT: [
    "Die Anfrage hat zu lange gedauert. Prüfe den Stand und versuche es erneut.",
    "The request timed out. Check the current state and retry.",
  ],
  JSON_RESERVATION_TIMEOUT: [
    "Die Reservierung hat zu lange gedauert. Versuche es erneut.",
    "The reservation timed out. Please try again.",
  ],
  JSON_FINANCE_BUSY: [
    "Der Server verarbeitet gerade viele Anfragen. Bitte kurz warten und erneut versuchen.",
    "The server is currently busy. Please wait a moment and retry.",
  ],
  JSON_FINANCE_UNAVAILABLE: [
    "Der Dienst ist vorübergehend nicht erreichbar. Bitte später erneut versuchen.",
    "The service is temporarily unavailable. Please try again later.",
  ],
  JSON_BODY_TOO_LARGE: [
    "Die Datei oder Anfrage ist zu groß. Verkleinere eingebettete Dateien oder teile das Paket auf.",
    "The file or request is too large. Reduce embedded files or split the package.",
  ],
  JSON_AUTHENTICATION_REQUIRED: [
    "Melde dich erneut an und prüfe den Stand vor einem weiteren Versuch.",
    "Sign in again and check the current state before retrying.",
  ],
  JSON_BACKEND_NOT_CONFIGURED: [
    "Die Backend-Konfiguration fehlt in dieser Umgebung.",
    "Backend configuration is missing in this environment.",
  ],
  JSON_OFFER_REQUIRED: [
    "Für eine Veröffentlichung muss das Paket ein Angebot enthalten.",
    "Publishing requires an offer section in the package.",
  ],
  JSON_ASSIGNMENT_REQUIRES_PUBLICATION: [
    "Eine Direktzuweisung erfordert Veröffentlichung und eine benannte Lehrkraft.",
    "Direct assignment requires publication and a named lecturer.",
  ],
  JSON_COMPANY_COURSE_JSON_PACKAGE: [
    "Dieses Paket enthält Optionen, die für Unternehmens-Uploads nicht zulässig sind.",
    "This package contains options that are not allowed for company uploads.",
  ],
};

function httpStatus(error: unknown) {
  if (!error || typeof error !== "object" || !("status" in error)) return;
  const status = error.status;
  if (
    typeof status === "number" &&
    Number.isInteger(status) &&
    status >= 400 &&
    status <= 599
  )
    return status;
}

/** Never print payloads, database messages, raw parser excerpts or request headers. */
function transferCode(error: unknown): string {
  if (error instanceof SyntaxError) return "JSON_SYNTAX";
  if (error instanceof ZodError) return "JSON_SCHEMA";
  if (
    error &&
    typeof error === "object" &&
    "code" in error &&
    typeof error.code === "string" &&
    /^(?:[A-Z0-9]{5}|PT\d{3}|PGRST\d{3}|JSON_[A-Z_]{1,32})$/.test(error.code)
  )
    return error.code;
  if (error instanceof Error) {
    if (
      /^(?:record_identity|record_size|calendar_range_invalid|calendar_no_commands|calendar_too_many_commands|account_changed|size)$/.test(
        error.message,
      )
    )
      return "JSON_" + error.message.toUpperCase();
    if (error.name === "TimeoutError") return "TRANSFER_TIMEOUT";
    if (error.name === "AbortError") return "TRANSFER_ABORTED";
  }
  const status = httpStatus(error);
  return status ? "HTTP_" + status : "TRANSFER_FAILED";
}

export function TransferDiagnostic({
  error,
  stage,
}: {
  error: unknown;
  stage: keyof typeof stages;
}) {
  const { i18n } = useTranslation();
  const de = i18n.language.startsWith("de");
  if (error == null) return null;
  const status = httpStatus(error);
  const code = transferCode(error);
  const help = guidance[code] ?? guidance["HTTP_" + status];
  const location =
    error instanceof SyntaxError
      ? /\bline (\d+) column (\d+)\b/i.exec(error.message)
      : null;
  const position =
    error instanceof SyntaxError
      ? /\bposition (\d+)\b/i.exec(error.message)?.[1]
      : null;
  return (
    <div className="transfer-diagnostic">
      <small>
        {stages[stage][de ? 0 : 1]} · <code>{code}</code>
        {status && !code.startsWith("HTTP_") && " · HTTP " + status}
        {location
          ? " · " +
            (de ? "Zeile " : "Line ") +
            location[1] +
            (de ? ", Spalte " : ", column ") +
            location[2]
          : position && " · Position " + position}
      </small>
      {help && <div>{help[de ? 0 : 1]}</div>}
      {error instanceof ZodError && (
        <ul>
          {error.issues.slice(0, 5).map((issue, index) => (
            <li key={index}>
              <code>
                {issue.path
                  .map((part) =>
                    typeof part === "number" ||
                    /^[a-zA-Z_][a-zA-Z0-9_]{0,47}$/.test(String(part))
                      ? String(part)
                      : "?",
                  )
                  .join(".") || "$"}
              </code>
              {" · "}
              <code>{issue.code}</code>
            </li>
          ))}
          {error.issues.length > 5 && (
            <li>
              +{error.issues.length - 5} {de ? "weitere" : "more"}
            </li>
          )}
        </ul>
      )}
    </div>
  );
}
