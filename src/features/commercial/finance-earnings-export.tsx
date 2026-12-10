/** Prepare an earnings CSV on demand within the native session that requested it. */
import { useEffect, useRef, useState } from "react";
import { useMutation } from "@tanstack/react-query";
import { Download } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { useOnline } from "../../lib/online";
import { requireExportSession } from "../auth/export-session";
import { collectEarningsExport, downloadCsv } from "./api";
import "./i18n";

/** Read the complete current scope without caching earnings on the exports route. */
export function FinanceEarningsExport({
  actor,
  boundary,
  all,
}: {
  actor: string;
  boundary: string | null;
  all: boolean;
}) {
  const { t } = useTranslation("commercial");
  const online = useOnline();
  const controller = useRef<AbortController | null>(null);
  const [empty, setEmpty] = useState(false);
  const [downloadFailed, setDownloadFailed] = useState(false);
  useEffect(() => () => controller.current?.abort(), []);
  const request = useMutation({
    networkMode: "always",
    gcTime: 0,
    mutationFn: async ({ signal }: AbortController) => {
      signal.throwIfAborted();
      await requireExportSession(actor, boundary);
      const rows = await collectEarningsExport(all, signal);
      signal.throwIfAborted();
      await requireExportSession(actor, boundary);
      signal.throwIfAborted();
      return rows;
    },
  });

  function exportEarnings() {
    controller.current?.abort();
    const active = new AbortController();
    controller.current = active;
    setEmpty(false);
    setDownloadFailed(false);
    request.mutate(active, {
      onSuccess(rows) {
        try {
          if (active.signal.aborted) return;
          if (!rows.length) {
            setEmpty(true);
            return;
          }
          downloadCsv("luminovia-earnings.csv", [
            [
              t("assignment"),
              t("lecturer"),
              t("client"),
              t("dates"),
              t("total"),
              "ISO 4217",
              t("status"),
            ],
            ...rows.map((row) => [
              row.title,
              row.lecturer_name,
              row.customer_name,
              row.starts_at,
              row.total_amount,
              row.currency,
              row.stage === "review" ? t("invoiceReviewStage") : t(row.stage),
            ]),
          ]);
        } catch {
          setDownloadFailed(true);
        } finally {
          request.reset();
        }
      },
    });
  }

  return (
    <div>
      {(request.isError || downloadFailed) && (
        <Notice kind="error">{t("earningsExportFailed")}</Notice>
      )}
      {empty && <Notice>{t("noEarnings")}</Notice>}
      <Button
        type="button"
        variant="secondary"
        disabled={!online || request.isPending}
        onClick={exportEarnings}
      >
        <Download size={16} aria-hidden="true" />
        {t(request.isPending ? "earningsExportLoading" : "exportEarnings")}
      </Button>
    </div>
  );
}
