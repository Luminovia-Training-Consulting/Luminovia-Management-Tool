/** Personal payment receipts in the current reporting month, grouped by original currency. */
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { DateTime } from "luxon";
import { useTranslation } from "react-i18next";
import { ErrorState, Loading, TextLink } from "../../components/common";
import { money } from "../../lib/dates";
import { useDeadlineClock } from "../../lib/deadline-clock";
import { analyticsReportQuery } from "../analytics/api";

/** Reuse the personal report's recorded, non-voided payments and repayment adjustments. */
export function PaidThisMonth({
  actor,
  zone,
}: {
  actor: string;
  zone: string;
}) {
  const { t, i18n } = useTranslation("dashboard");
  const [observed, setObserved] = useState(Date.now);
  const month = DateTime.fromMillis(observed, {
    zone,
  }).startOf("month");
  const nextMonth = month.plus({ months: 1 });
  useDeadlineClock(nextMonth.toMillis(), setObserved);
  const from = month.toISODate() ?? "";
  const report = useQuery({
    ...analyticsReportQuery(actor, "personal", null, {
      from,
      through: nextMonth.minus({ days: 1 }).toISODate() ?? "",
    }),
    refetchInterval: false,
  });
  const result = report.isSuccess
    ? report.data.months.find((row) => row.month === from)
    : undefined;
  const received = Object.entries(result?.currencies ?? {}).flatMap(
    ([currency, row]) =>
      row?.lecturer_cash ? [[currency, row.lecturer_cash] as const] : [],
  );
  return (
    <div className="dashboard-paid-month">
      <h3>{t("paidThisMonth")}</h3>
      {report.isPending && <Loading />}
      {report.isError && <ErrorState retry={() => void report.refetch()} />}
      {report.isSuccess &&
        (received.length ? (
          <ul className="dashboard-paid-currencies">
            {received.map(([currency, amount]) => (
              <li key={currency}>{money(amount, currency, i18n.language)}</li>
            ))}
          </ul>
        ) : (
          <p className="muted">{t("noMonthlyPayments")}</p>
        ))}
      <TextLink to="/finance">{t("openOwnFinance")}</TextLink>
    </div>
  );
}
