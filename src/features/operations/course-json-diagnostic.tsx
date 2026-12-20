import { useTranslation } from "react-i18next";
import { TransferDiagnostic } from "../../components/transfer-diagnostic";
import { CourseJsonValidationError } from "./course-json-package";
import { courseJsonContext } from "./course-json-context";
import { getCourseJsonRejection } from "./course-json-import-review";

const localCodes = new Set([
  "course_json_material_limit",
  "course_json_material_pending",
  "course_json_material_changed",
  "course_json_export_source",
  "course_json_export_scope_violation",
  "course_json_export_unavailable",
  "course_json_export_empty",
  "course_json_archive_invalid",
  "course_json_archive_empty",
  "course_json_batch_file_count",
  "course_json_batch_bytes",
  "course_json_batch_destination",
  "course_json_existing_match",
  "course_json_parallel_base_not_imported",
  "course_json_duplicate_reviewed_item",
  "invalid_course_json",
  "unsupported_type",
  "access_denied",
  "file_size",
  "scanner_unavailable",
  "scan_rejected",
  "upload_failed",
  "upload_not_allowed",
  "upload_busy",
  "invalid_request",
  "idempotency_conflict",
  "version_superseded",
  "authentication_required",
  "origin_not_allowed",
  "deletion_unavailable",
  "offline",
]);

function diagnosticError(error: unknown) {
  if (error instanceof CourseJsonValidationError && error.syntax)
    return error.syntax;
  const { status, step } = courseJsonContext(error);
  if (step === "upload" && status === 408)
    return { code: "JSON_UPLOAD_TIMEOUT", status };
  if (
    error instanceof Error &&
    error.message === "upload_failed" &&
    "transport" in error
  ) {
    if (error.transport === "network")
      return { code: "JSON_UPLOAD_NETWORK", status };
    if (error.transport === "timeout")
      return { code: "JSON_UPLOAD_TIMEOUT", status };
    if (error.transport === "invalid_response")
      return { code: "JSON_UPLOAD_RESPONSE", status };
  }
  if (error instanceof Error && localCodes.has(error.message))
    return {
      code: "JSON_" + error.message.replace(/^course_json_/, "").toUpperCase(),
      status,
    };
  if (status && error && typeof error === "object" && !("status" in error))
    return { code: "code" in error ? error.code : undefined, status };
  return error;
}

function attachmentHint(error: unknown) {
  const { step, status } = courseJsonContext(error);
  if (step === "upload" && status === 408) return "diagnosticUploadTimeout";
  if (step === "lookup") return "diagnosticLookup";
  if (step !== "upload" || !(error instanceof Error))
    return "diagnosticStaging";
  switch (error.message) {
    case "scanner_unavailable":
      return "diagnosticScanner";
    case "scan_rejected":
      return "diagnosticRejected";
    case "upload_not_allowed":
    case "access_denied":
      return "diagnosticUploadAccess";
    case "idempotency_conflict":
    case "version_superseded":
      return "diagnosticUploadConflict";
    default:
      return status === 401 ||
        status === 403 ||
        status === 413 ||
        status === 415
        ? "diagnosticStaging"
        : "diagnosticUpload";
  }
}

function safeId(value: unknown) {
  return typeof value === "string" &&
    /^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$/i.test(
      value,
    )
    ? value
    : undefined;
}

function validationMessage(code?: string) {
  switch (code) {
    case "syntax":
      return "diagnosticSyntax";
    case "size":
      return "diagnosticSize";
    case "file_size":
      return "diagnosticFileSize";
    case "digest":
      return "diagnosticDigest";
    case "unrecognized_keys":
      return "diagnosticUnknown";
    case "invalid_type":
      return "diagnosticType";
    case "too_small":
      return "diagnosticSmall";
    case "too_big":
      return "diagnosticLarge";
    default:
      return "diagnosticFormat";
  }
}

/** Never echo a server message, a payload, a raw filename or a session identifier. */
export function CourseJsonDiagnostic({
  error,
  stage,
  item,
  requestId,
}: {
  error: unknown;
  stage: "read" | "preview" | "import" | "export";
  item?: number;
  requestId?: string;
}) {
  const { t } = useTranslation("courseJsonTransfer");
  const { material } = courseJsonContext(error);
  const reference = safeId(requestId);
  const nativeTrace =
    error &&
    typeof error === "object" &&
    "hint" in error &&
    typeof error.hint === "string"
      ? /^request_id=([1-9]\d{0,19})$/.exec(error.hint)?.[1]
      : undefined;
  const trace =
    nativeTrace ??
    (error && typeof error === "object"
      ? safeId(
          "correlation_id" in error
            ? error.correlation_id
            : "request_id" in error
              ? error.request_id
              : undefined,
        )
      : undefined);
  const details = [
    item && t("diagnosticItem", { index: item }),
    material && t("diagnosticMaterial", { index: material }),
    reference && t("diagnosticImport", { id: reference }),
    trace && trace !== reference && t("diagnosticTrace", { id: trace }),
  ].filter(Boolean);
  return (
    <>
      {stage === "preview" &&
        getCourseJsonRejection(error) === "batchImportSession" && (
          <div>{t("batchImportSession")}</div>
        )}
      {stage === "preview" &&
        getCourseJsonRejection(error) === "batchImportAccess" && (
          <div>{t("batchImportAccess")}</div>
        )}
      {stage === "import" && material && <div>{t(attachmentHint(error))}</div>}
      <TransferDiagnostic error={diagnosticError(error)} stage={stage} />
      {error instanceof CourseJsonValidationError &&
        error.issues.length > 0 && (
          <ul className="course-json-list">
            {error.issues
              .slice(0, 5)
              .map(({ path, code, pricingIssue }, index) => (
                <li key={index}>
                  <code>{path}</code>{" "}
                  {t(pricingIssue ?? validationMessage(code))}
                  {code && <small> · {code}</small>}
                </li>
              ))}
          </ul>
        )}
      {details.length > 0 && (
        <small className="course-json-diagnostic">{details.join(" · ")}</small>
      )}
    </>
  );
}
