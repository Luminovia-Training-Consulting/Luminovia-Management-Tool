/** Export the signed-in finance report in a portable JSON or spreadsheet-safe CSV form. */
import { useState } from "react";
import { useMutation } from "@tanstack/react-query";
import { Download } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { saveBlob } from "../../lib/blob-download";
import { downloadCsv } from "../../lib/csv";
import { useOnline } from "../../lib/online";
import { requireExportSession } from "../auth/export-session";
import { readAnalyticsReport } from "./api";
import type { FinanceReportSelection } from "./finance-report-selection";
import type { AnalyticsReport } from "./schema";

type ReportFormat = "csv" | "json";

const workloadColumns = [
  "past_assignments",
  "future_assignments",
  "past_minutes",
  "future_minutes",
  "open_positions",
] as const;
const moneyColumns = [
  "past_net",
  "future_net",
  "past_gross",
  "future_gross",
  "missing_gross",
  "lecturer_cash",
  "customer_cash",
] as const;

/** Workload occurs once per month. Currency rows carry only financial values to avoid multiplying counts. */
function financeCsvRows(
  report: AnalyticsReport,
  selection: FinanceReportSelection,
) {
  const { scope, organisation, period } = selection;
  const emptyWorkload = workloadColumns.map(() => null);
  const emptyMoney = moneyColumns.map(() => null);
  return [
    [
      "scope",
      "organisation_id",
      "from",
      "through",
      "time_zone",
      "month",
      "history",
      "forecast",
      "row_type",
      "currency",
      ...workloadColumns,
      ...moneyColumns,
    ],
    ...report.months.flatMap((month) => {
      const periodFields = [
        scope,
        organisation,
        period.from,
        period.through,
        report.time_zone,
        month.month,
        month.history,
        month.forecast,
      ];
      return [
        [
          ...periodFields,
          "workload",
          null,
          ...workloadColumns.map((column) => month[column]),
          ...emptyMoney,
        ],
        ...Object.entries(month.currencies).map(([currency, values]) => [
          ...periodFields,
          "currency",
          currency,
          ...emptyWorkload,
          ...moneyColumns.map((column) => values[column]),
        ]),
      ];
    }),
  ];
}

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
    mutationFn: async (format: ReportFormat) => {
      const { access_token: accessToken } = await requireExportSession(
        actor,
        boundary,
      );
      const report = await readAnalyticsReport(scope, organisation, period, {
        accessToken,
      });
      await requireExportSession(actor, boundary);
      return { report, format };
    },
  });

  function exportReport(format: ReportFormat) {
    setDeliveryFailed(false);
    // Per-call handlers are discarded when changing the report selection or leaving the page.
    download.mutate(format, {
      onSuccess({ report, format: exportedFormat }) {
        if (!navigator.onLine) return;
        try {
          const filename = `luminovia-finance-analytics-${scope}-${period.from}-${period.through}.${exportedFormat}`;
          if (exportedFormat === "csv") {
            downloadCsv(filename, financeCsvRows(report, selection));
            return;
          }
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
            filename,
          );
        } catch {
          setDeliveryFailed(true);
        }
      },
    });
  }

  return (
    <div>
      <div className="page-actions">
        {(["csv", "json"] as const).map((format) => (
          <Button
            key={format}
            type="button"
            variant="secondary"
            disabled={!online || download.isPending}
            onClick={() => exportReport(format)}
          >
            <Download size={16} aria-hidden="true" />
            {t(
              download.isPending && download.variables === format
                ? "financeJsonPreparing"
                : format === "csv"
                  ? "financeCsvDownload"
                  : "financeJsonDownload",
            )}
          </Button>
        ))}
      </div>
      {(download.isError || deliveryFailed) && (
        <Notice kind="error">{t("financeJsonError")}</Notice>
      )}
    </div>
  );
}
