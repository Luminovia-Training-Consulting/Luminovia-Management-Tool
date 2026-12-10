/** Bind each uncached finance download to its report selection and native session. */
import { useLayoutEffect, useRef } from "react";
import { useMutation } from "@tanstack/react-query";
import { requireExportSession } from "../auth/export-session";

type ReportFormat = "csv" | "json";
type ReportAccess = { accessToken: string; signal: AbortSignal };

/** Export controls are keyed by selection, so unmount cancels the scoped read. */
export function useFinanceReportExport<Report>(
  actor: string,
  boundary: string | null,
  read: (access: ReportAccess) => Promise<Report>,
) {
  const request = useRef<AbortController | null>(null);
  useLayoutEffect(() => () => request.current?.abort(), []);
  const mutation = useMutation({
    gcTime: 0,
    networkMode: "always",
    mutationFn: async ({
      signal,
    }: {
      format: ReportFormat;
      signal: AbortSignal;
    }) => {
      signal.throwIfAborted();
      const { access_token: accessToken } = await requireExportSession(
        actor,
        boundary,
      );
      signal.throwIfAborted();
      const report = await read({ accessToken, signal });
      signal.throwIfAborted();
      await requireExportSession(actor, boundary);
      signal.throwIfAborted();
      return report;
    },
  });

  function start(format: ReportFormat, deliver: (report: Report) => void) {
    request.current?.abort();
    const controller = new AbortController();
    request.current = controller;
    mutation.mutate(
      { format, signal: controller.signal },
      {
        onSuccess: (report) => {
          if (!controller.signal.aborted && navigator.onLine) deliver(report);
        },
      },
    );
  }

  return {
    start,
    format: mutation.variables?.format,
    isPending: mutation.isPending,
    isError: mutation.isError,
  };
}
