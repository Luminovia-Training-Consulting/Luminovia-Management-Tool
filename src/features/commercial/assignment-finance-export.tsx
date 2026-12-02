/** Authorised reconciliation export for a selected period on the staff finance page. */
import { useId, useState } from "react";
import { useMutation } from "@tanstack/react-query";
import { DateTime } from "luxon";
import { Download } from "lucide-react";
import { useTranslation } from "react-i18next";
import { z } from "zod";
import { Field, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { requireOnline, useOnline } from "../../lib/online";
import { db } from "../../lib/supabase";
import { sessionCacheBoundary } from "../auth/session-cache-boundary";
import { saveAssignmentFinanceExport } from "./assignment-finance-export-file";
import { assignmentFinanceExportSchema } from "./assignment-finance-schema";
import "./assignment-finance-i18n";
import "./commercial.css";

export default function AssignmentFinanceExport({
  actor,
  boundary,
  zone,
}: {
  actor: string;
  boundary: string | null;
  zone: string;
}) {
  const { t } = useTranslation("assignmentFinance");
  const online = useOnline();
  const fieldId = useId();
  const [open, setOpen] = useState(false);
  const [from, setFrom] = useState(() =>
    DateTime.now().setZone(zone).minus({ days: 29 }).toISODate()!,
  );
  const [through, setThrough] = useState(() =>
    DateTime.now().setZone(zone).toISODate()!,
  );
  const [requested, setRequested] = useState(false);
  const [outcome, setOutcome] = useState<"empty" | "ready" | "failed">();
  const download = useMutation({
    gcTime: 0,
    networkMode: "always",
    mutationFn: async () => {
      requireOnline();
      const client = db();
      const { data, error } = await client.rpc(
        "assignment_finance_export",
        { p_from: from, p_through: through },
        { get: true },
      );
      if (error) throw error;
      const report = assignmentFinanceExportSchema.parse(data);
      const latest = await client.auth.getSession();
      requireOnline();
      if (
        latest.error ||
        latest.data.session?.user.id !== actor ||
        sessionCacheBoundary(latest.data.session?.access_token) !== boundary ||
        report.from !== from ||
        report.through !== through
      )
        throw new Error("Export context changed");
      return report;
    },
  });
  const begin = DateTime.fromISO(from, { zone: "UTC" });
  const end = DateTime.fromISO(through, { zone: "UTC" });
  const days = end.diff(begin, "days").days;
  const valid = begin.isValid && end.isValid && days >= 0 && days < 93;
  const tooMany = z
    .object({ code: z.literal("54000") })
    .safeParse(download.error).success;

  /** The per-call callback is retired when the export control unmounts. */
  function requestDownload(format: "csv" | "json") {
    setRequested(true);
    setOutcome(undefined);
    if (!valid) return;
    download.mutate(undefined, {
      onSuccess(report) {
        if (!navigator.onLine) {
          setOutcome("failed");
          return;
        }
        if (!report.assignments.length) {
          setOutcome("empty");
          return;
        }
        try {
          saveAssignmentFinanceExport(report, format);
          setOutcome("ready");
        } catch {
          setOutcome("failed");
        }
      },
    });
  }

  return (
    <>
      <Button
        type="button"
        variant="secondary"
        disabled={!online}
        onClick={() => {
          download.reset();
          setOutcome(undefined);
          setRequested(false);
          setOpen(true);
        }}
      >
        <Download size={16} aria-hidden="true" />
        {t("exportTitle")}
      </Button>
      <Dialog
        open={open}
        onOpenChange={setOpen}
        closeDisabled={download.isPending}
        title={t("exportDialogTitle")}
        description={t("exportDescription")}
      >
        <div className="section-stack settlement-export-dialog">
          <div className="form-row">
            <Field id={`${fieldId}-from`} label={t("exportFrom")}>
              <input
                id={`${fieldId}-from`}
                type="date"
                value={from}
                disabled={download.isPending}
                onChange={(event) => {
                  setFrom(event.target.value);
                  download.reset();
                  setOutcome(undefined);
                }}
              />
            </Field>
            <Field id={`${fieldId}-through`} label={t("exportThrough")}>
              <input
                id={`${fieldId}-through`}
                type="date"
                value={through}
                disabled={download.isPending}
                onChange={(event) => {
                  setThrough(event.target.value);
                  download.reset();
                  setOutcome(undefined);
                }}
              />
            </Field>
          </div>
          {requested && !valid && (
            <Notice kind="error">{t("exportPeriod")}</Notice>
          )}
          {(download.isError || outcome === "failed") && (
            <Notice kind="error">
              {t(tooMany ? "exportLimit" : "exportFailure")}
            </Notice>
          )}
          {download.isPending && (
            <p role="status" className="muted">
              {t("exportPending")}
            </p>
          )}
          {(outcome === "empty" || outcome === "ready") && (
            <Notice>
              {t(outcome === "empty" ? "exportEmpty" : "exportReady")}
            </Notice>
          )}
          <div className="form-actions">
            {(["csv", "json"] as const).map((format) => (
              <Button
                key={format}
                type="button"
                variant={format === "csv" ? "default" : "secondary"}
                disabled={!online || download.isPending}
                onClick={() => requestDownload(format)}
              >
                {t(format === "csv" ? "exportCsv" : "exportJson")}
              </Button>
            ))}
          </div>
        </div>
      </Dialog>
    </>
  );
}
