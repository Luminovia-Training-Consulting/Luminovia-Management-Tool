import { useState } from "react";
import { useMutation } from "@tanstack/react-query";
import { Download } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { saveBlob } from "../../lib/blob-download";
import { useOnline } from "../../lib/online";
import { requireExportSession } from "../auth/export-session";
import { readAnalyticsReport } from "./api";
import type { FinanceReportSelection } from "./finance-report-selection";

/** Refresh the exact native projection and deliver it only in its active session. */
export function FinanceReportExport({
  selection,
  boundary,
}: {
  selection: FinanceReportSelection;
  boundary: string | null;
}) {
  const { t } = useTranslation("analytics");
  const online = useOnline();
  const [deliveryFailed, setDeliveryFailed] = useState(false);
  const { actor, scope, organisation, period } = selection;
  const download = useMutation({
    gcTime: 0,
    networkMode: "always",
    mutationFn: async () => {
      const { access_token: accessToken } = await requireExportSession(
        actor,
        boundary,
      );
      const report = await readAnalyticsReport(scope, organisation, period, {
        accessToken,
      });
      await requireExportSession(actor, boundary);
      return report;
    },
  });

  function exportReport() {
    setDeliveryFailed(false);
    // Per-call handlers are discarded when changing the report selection or leaving the page.
    download.mutate(undefined, {
      onSuccess(report) {
        if (!navigator.onLine) return;
        try {
          const payload = {
            schema_version: "luminovia.finance-analytics/1",
            scope,
            organisation_id: organisation,
            period,
            report,
          };
          saveBlob(
            new Blob([JSON.stringify(payload, null, 2) + "\n"], {
              type: "application/json",
            }),
            `luminovia-finance-analytics-${scope}-${period.from}-${period.through}.json`,
          );
        } catch {
          setDeliveryFailed(true);
        }
      },
    });
  }

  return (
    <div>
      <Button
        type="button"
        variant="secondary"
        disabled={!online || download.isPending}
        onClick={exportReport}
      >
        <Download size={16} aria-hidden="true" />
        {t(download.isPending ? "financeJsonPreparing" : "financeJsonDownload")}
      </Button>
      {(download.isError || deliveryFailed) && (
        <Notice kind="error">{t("financeJsonError")}</Notice>
      )}
    </div>
  );
}
