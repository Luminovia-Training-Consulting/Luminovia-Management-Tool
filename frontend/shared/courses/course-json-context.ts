/** Keep the original error for retry classification, including frozen SDK errors. */
type FailureContext = {
  material?: number;
  status?: number;
  step?: "lookup" | "upload";
};
const context = new WeakMap<object, FailureContext>();

export function courseJsonContext(error: unknown): FailureContext {
  if (!error || typeof error !== "object") return {};
  const status =
    "status" in error && typeof error.status === "number"
      ? error.status
      : undefined;
  return { status, ...context.get(error) };
}

export function courseJsonFailure(
  error: unknown,
  detail: FailureContext,
): never {
  if (error && typeof error === "object")
    context.set(error, { ...context.get(error), ...detail });
  throw error;
}

/** Reuse the reviewed client ID only after transport or temporary gateway failures. */
export function temporaryUploadFailure(error: unknown) {
  const { step, status } = courseJsonContext(error);
  if (step !== "upload") return false;
  if (status) return [408, 502, 503, 504].includes(status);
  return (
    error instanceof Error &&
    "transport" in error &&
    (error.transport === "timeout" || error.transport === "network")
  );
}
