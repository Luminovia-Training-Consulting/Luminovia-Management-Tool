/** Keep authorization checks and protected network transfers responsive to cancellation. */
export const transferSessionTimeout = 30_000;
export const protectedDownloadTimeout = 10 * 60_000;

/** Bound the caller's wait even when a native Auth promise cannot be cancelled. */
export async function withTransferDeadline<T>(
  caller: AbortSignal | undefined,
  timeout: number,
  transfer: (signal: AbortSignal) => Promise<T>,
): Promise<T> {
  caller?.throwIfAborted();
  const controller = new AbortController();
  const { signal } = controller;
  const cancel = () => controller.abort(caller?.reason);
  caller?.addEventListener("abort", cancel, { once: true });
  const timer = setTimeout(
    () =>
      controller.abort(new DOMException("Transfer timed out", "TimeoutError")),
    timeout,
  );
  let rejectTransfer!: (cause: unknown) => void;
  const cancelled = new Promise<never>((_, reject) => {
    rejectTransfer = reject;
  });
  const fail = () => rejectTransfer(signal.reason);
  signal.addEventListener("abort", fail, { once: true });
  try {
    return await Promise.race([transfer(signal), cancelled]);
  } finally {
    clearTimeout(timer);
    signal.removeEventListener("abort", fail);
    caller?.removeEventListener("abort", cancel);
  }
}
