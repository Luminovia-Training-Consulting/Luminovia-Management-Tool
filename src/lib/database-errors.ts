/** Recognize PostgreSQL's insufficient_privilege response by its SQLSTATE. */
export function isDatabasePermissionDenied(error: unknown): boolean {
  return (
    typeof error === "object" &&
    error !== null &&
    "code" in error &&
    error.code === "42501"
  );
}

// Never render database messages, URLs or document names from an untrusted response.
export function readFailure(error: unknown) {
  if (!error || typeof error !== "object") return;
  const raw = "code" in error ? error.code : undefined;
  const code = typeof raw === "string" ? raw : "";
  const status =
    "status" in error && typeof error.status === "number" ? error.status : 0;
  if (code === "42501" || status === 403)
    return { key: "readForbidden", code: code === "42501" ? code : "403" };
  if (status === 401 || code === "PGRST301")
    return { key: "readSession", code: "401" };
  if (code === "PT429" || status === 429)
    return { key: "readBusy", code: "429" };
  if (code === "57014" || status === 408 || status === 504)
    return { key: "readTimeout", code: status || code };
  if (
    [
      "finance_busy",
      "portal_busy",
      "portal_unavailable",
      "finance_unavailable",
    ].includes(code)
  )
    return { key: "readService", code };
  if (status === 502 || status === 503 || code === "PT503" || code === "PT502")
    return { key: "readService", code: status || code };
}

export function retryRead(attempt: number, error: unknown) {
  if (attempt > 0) return false;
  const failure = readFailure(error);
  return (
    !failure || failure.key === "readTimeout" || failure.key === "readService"
  );
}

export function readRequestId(error: unknown) {
  const response = error instanceof Error && error.cause ? error.cause : error;
  if (!response || typeof response !== "object" || !("request_id" in response))
    return;
  const id = response.request_id;
  if (typeof id === "number" && Number.isSafeInteger(id) && id > 0) return id;
}
