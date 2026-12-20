/** Keep the original error for retry classification, including frozen SDK errors. */
type FailureContext = { material?: number; status?: number };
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
