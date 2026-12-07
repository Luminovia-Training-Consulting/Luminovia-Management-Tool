/** Use one personal monthly report for the dashboard's schedule and financial figures. */
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { DateTime } from "luxon";
import { useTranslation } from "react-i18next";
import { ArrowUpRight, ChartNoAxesCombined } from "lucide-react";
import { Link } from "react-router-dom";
import { ErrorState, Loading, TextLink } from "../../components/common";
import { money } from "../../lib/dates";
import { useDeadlineClock } from "../../lib/deadline-clock";
import { analyticsReportQuery } from "../analytics/api";

export function useDashboardMonth(
  actor: string,
  zone: string,
  enabled: boolean,
) {
  const [observed, setObserved] = useState(Date.now);
  const month = DateTime.fromMillis(observed, {
    zone,
  }).startOf("month");
  const nextMonth = month.plus({ months: 1 });
  useDeadlineClock(enabled ? nextMonth.toMillis() : Infinity, setObserved);
  const from = month.toISODate() ?? "";
  const report = useQuery({
    ...analyticsReportQuery(actor, "personal", null, {
      from,
      through: nextMonth.minus({ days: 1 }).toISODate() ?? "",
    }),
    enabled,
    refetchInterval: false,
  });
  const result = report.isSuccess
    ? report.data.months.find((row) => row.month === from)
    : undefined;
  return { report, result, month };
}

type DashboardMonth = ReturnType<typeof useDashboardMonth>;

/** Show recorded payments after repayments, in their original currencies. */
export function PaidThisMonth({ overview }: { overview: DashboardMonth }) {
  const { t, i18n } = useTranslation("dashboard");
  const { report, result } = overview;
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

/** The report counts agreed amounts by their block's first session, not by payment date. */
export function DashboardMonthForecast({
  overview,
}: {
  overview: DashboardMonth;
}) {
  const { t, i18n } = useTranslation("dashboard");
  const { report, result, month } = overview;
  const hours = result
    ? new Intl.NumberFormat(i18n.language, {
        style: "unit",
        unit: "hour",
        maximumFractionDigits: 2,
      }).format((result.past_minutes + result.future_minutes) / 60)
    : null;
  const fees = Object.entries(result?.currencies ?? {}).flatMap(
    ([currency, row]) =>
      row?.future_net ? [[currency, row.future_net] as const] : [],
  );
  return (
    <Link
      className="dashboard-metric dashboard-metric-forecast tone-card"
      data-tone="violet"
      to="/finance"
    >
      <span>{t("monthlyForecast")}</span>
      <ArrowUpRight
        size={16}
        className="dashboard-metric-arrow"
        aria-hidden="true"
      />
      {hours === null ? (
        <p className="muted">
          {t(report.isPending ? "forecastLoading" : "forecastUnavailable")}
        </p>
      ) : (
        <>
          <div className="dashboard-forecast-hours">
            <strong>{hours}</strong>
            <small>
              {t("scheduledHoursInMonth", {
                month: month
                  .setLocale(i18n.language)
                  .toLocaleString({ month: "long" }),
              })}
            </small>
          </div>
          <ChartNoAxesCombined size={22} aria-hidden="true" />
          <div className="dashboard-forecast-money">
            <small>{t("confirmedNewAssignmentFees")}</small>
            {fees.length ? (
              <ul>
                {fees.map(([currency, amount]) => (
                  <li key={currency}>
                    {money(amount, currency, i18n.language)}
                  </li>
                ))}
              </ul>
            ) : (
              <small>{t("noNewAssignmentFees")}</small>
            )}
          </div>
        </>
      )}
    </Link>
  );
}
