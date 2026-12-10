/** Release only a fresh authorised report for the current lecturer, period and session. */
import { useState } from "react";
import { useMutation } from "@tanstack/react-query";
import { Download } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { saveBlob } from "../../lib/blob-download";
import { csvCell } from "../../lib/csv";
import { useOnline } from "../../lib/online";
import { requireExportSession } from "../auth/export-session";
import { readStaffLecturerFinanceReport } from "./lecturer-finance-api";
import {
  visibleLecturerFinance,
  type StaffLecturerFinanceReport,
} from "./lecturer-finance-schema";
import type { AnalyticsPeriod } from "./period";
import "./lecturer-finance-i18n";

const schemaVersion = "luminovia.lecturer-finance/1";
const financialColumns = [
  "confirmed_fee",
  "invoiced",
  "outstanding",
  "paid",
  "invoice_count",
] as const;
const grossColumns = ["gross", "platform", "missing_gross"] as const;
type Format = "csv" | "json";

/** Preserve verified decimal values as numbers in spreadsheets, even for negative cash flows. */
function exactQuantity(value: string | number | null) {
  const text = String(value ?? "");
  return /^-?\d+(?:\.\d+)?$/.test(text) ? `"${text}"` : '""';
}

/** Distinct row types keep activity totals out of repeated per-currency rows. */
function financeCsv(
  report: StaffLecturerFinanceReport,
  period: AnalyticsPeriod,
) {
  const columns = report.can_gross
    ? [...financialColumns, ...grossColumns]
    : financialColumns;
  const header = [
    "schema_version",
    "lecturer_id",
    "lecturer_name",
    "from",
    "through",
    "time_zone",
    "record_type",
    "month",
    "currency",
    "assignments",
    "sessions",
    "teaching_minutes",
    ...columns,
  ]
    .map(csvCell)
    .join(",");
  const identity = [
    schemaVersion,
    report.lecturer.id,
    report.lecturer.display_name,
    period.from,
    period.through,
    report.time_zone,
  ].map(csvCell);
  const rows = [header];
  const append = (
    bucket: StaffLecturerFinanceReport["totals"],
    month?: string,
  ) => {
    rows.push(
      [
        ...identity,
        ...[month ? "monthly_activity" : "total_activity", month, ""].map(
          csvCell,
        ),
        ...[bucket.assignments, bucket.sessions, bucket.teaching_minutes].map(
          exactQuantity,
        ),
        ...columns.map(() => '""'),
      ].join(","),
    );
    for (const entry of bucket.currencies) {
      rows.push(
        [
          ...identity,
          ...[
            month ? "monthly_currency" : "total_currency",
            month,
            entry.currency,
          ].map(csvCell),
          '""',
          '""',
          '""',
          ...columns.map((column) => exactQuantity(entry[column])),
        ].join(","),
      );
    }
  };
  append(report.totals);
  for (const month of report.months) append(month, month.month);
  return "\uFEFF" + rows.join("\r\n");
}

/** Render the two exports and discard late results when selection or authorisation changes. */
export function LecturerFinanceExport({
  actor,
  boundary,
  lecturer,
  period,
  allowGross,
}: {
  actor: string;
  boundary: string | null;
  lecturer: string;
  period: AnalyticsPeriod;
  allowGross: boolean;
}) {
  const { t } = useTranslation("lecturerFinance");
  const online = useOnline();
  const [deliveryFailed, setDeliveryFailed] = useState(false);
  const download = useMutation({
    gcTime: 0,
    networkMode: "always",
    mutationFn: async () => {
      const { access_token: accessToken } = await requireExportSession(
        actor,
        boundary,
      );
      const report = await readStaffLecturerFinanceReport(lecturer, period, {
        accessToken,
      });
      await requireExportSession(actor, boundary);
      return visibleLecturerFinance(report, allowGross);
    },
  });

  function startExport(format: Format) {
    setDeliveryFailed(false);
    // Per-call handlers are discarded by TanStack when the selection-keyed controls unmount.
    download.mutate(undefined, {
      onSuccess(report) {
        if (!navigator.onLine) return;
        try {
          const json = format === "json";
          const content = json
            ? JSON.stringify(
                { schema_version: schemaVersion, period, report },
                null,
                2,
              ) + "\n"
            : financeCsv(report, period);
          saveBlob(
            new Blob([content], {
              type: json ? "application/json" : "text/csv;charset=utf-8",
            }),
            `luminovia-lecturer-finance-${period.from}-${period.through}.${format}`,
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
            disabled={!online || !boundary || download.isPending}
            onClick={() => startExport(format)}
          >
            <Download size={16} aria-hidden="true" />
            {t(format)}
          </Button>
        ))}
      </div>
      {download.isPending && <p role="status">{t("preparing")}</p>}
      {(download.isError || deliveryFailed) && (
        <Notice kind="error">{t("exportError")}</Notice>
      )}
    </div>
  );
}
