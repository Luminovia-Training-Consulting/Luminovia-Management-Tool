/** Export a fresh, authorised learning report page without exposing cached results after sign-out. */
import { useEffect, useState } from "react";
import { useMutation } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { saveBlob } from "../../lib/blob-download";
import { downloadCsv } from "../../lib/csv";
import { requireOnline } from "../../lib/online";
import { db } from "../../lib/supabase";
import { learningExportRows } from "./learning-export";
import type { LearningAnalyticsReport } from "./learning-schema";
import type { AnalyticsPeriod } from "./period";

type ExportFormat = "csv" | "xlsx" | "print";

/** Prepare a fresh report and release it only while its report selection is mounted. */
export function LearningExportControls({
  actor,
  page,
  period,
  context,
  refresh,
}: {
  actor: string;
  page: number;
  period: AnalyticsPeriod;
  context: string;
  refresh: () => Promise<LearningAnalyticsReport>;
}) {
  const { t } = useTranslation("learningAnalytics");
  const [print, setPrint] = useState<ReturnType<typeof learningExportRows>>();
  const exportReport = useMutation({
    gcTime: 0,
    mutationFn: async (format: ExportFormat) => {
      requireOnline();
      const fresh = await refresh();
      if (fresh.courses.length === 0)
        throw new Error("empty_learning_report_page");
      const table = learningExportRows(fresh, period, t);
      const filename = `lms-${period.from}-${period.through}-${page}`;
      const xlsx =
        format === "xlsx"
          ? await (
              await import("../learning/attendance-xlsx")
            ).spreadsheetXlsxTemplate(table.headers, table.rows, "LMS")
          : null;
      const { data, error } = await db().auth.getSession();
      if (error || data.session?.user.id !== actor)
        throw new Error("account_changed");
      requireOnline();
      return { table, filename, xlsx };
    },
  });

  /** TanStack discards per-call handlers when the export control unmounts. */
  function startExport(format: ExportFormat) {
    exportReport.mutate(format, {
      onSuccess({ table, filename, xlsx }) {
        if (!navigator.onLine) return;
        if (format === "csv")
          downloadCsv(`${filename}.csv`, [table.headers, ...table.rows]);
        if (xlsx) saveBlob(xlsx, `${filename}.xlsx`);
        if (format === "print") setPrint(table);
      },
    });
  }

  useEffect(() => {
    if (!print) return;
    const dismiss = () => setPrint(undefined);
    window.addEventListener("afterprint", dismiss, { once: true });
    window.print();
    return () => window.removeEventListener("afterprint", dismiss);
  }, [print]);

  return (
    <div>
      <div className="page-actions">
        <Button
          type="button"
          variant="secondary"
          disabled={exportReport.isPending}
          onClick={() => startExport("csv")}
        >
          {t("reportCsv")}
        </Button>
        <Button
          type="button"
          variant="secondary"
          disabled={exportReport.isPending}
          onClick={() => startExport("xlsx")}
        >
          {t("reportXlsx")}
        </Button>
        <Button
          type="button"
          variant="secondary"
          disabled={exportReport.isPending}
          onClick={() => startExport("print")}
        >
          {t("reportPrint")}
        </Button>
      </div>
      {exportReport.isPending && <p role="status">{t("reportPreparing")}</p>}
      {exportReport.isError && (
        <Notice kind="error">{t("reportExportError")}</Notice>
      )}
      {print && (
        <section className="learning-report-print">
          <h1>{t("title")}</h1>
          <p>{context}</p>
          <p>{t("printedPage", { page })}</p>
          <table>
            <thead>
              <tr>
                {print.headers.map((header, index) => (
                  <th scope="col" key={index}>
                    {header}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {print.rows.map((row, index) => (
                <tr key={index}>
                  {row.map((cell, column) => (
                    <td key={column}>{cell ?? "—"}</td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </section>
      )}
    </div>
  );
}
