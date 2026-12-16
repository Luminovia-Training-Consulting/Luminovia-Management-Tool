/** Confirmed and potential course earnings, scoped by the existing forecast RPC. */
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { DateTime } from "luxon";
import { useTranslation } from "react-i18next";
import { ErrorState, Field, Loading } from "../../components/common";
import { currencyCodes, type CurrencyCode } from "../../lib/currencies";
import { exactAmount, exactCents } from "../../lib/exact-money";
import { forecastPeriodSchema, forecastQuery } from "../workbench/finance-api";
import { BarChart, ChartKey, ChartTable, type ChartSeries } from "./charts";
import { Totals } from "./report-ui";
import { forecastPeriod, reportDateLabel, type ForecastWindow } from "./period";

/** A missing amount is unavailable; a genuine zero stays visible. */
function total(values: ChartSeries["values"]) {
  let cents = 0;
  for (const value of values) {
    if (value === null) return null;
    const n = exactCents(value);
    if (n === null || !Number.isSafeInteger(cents + n)) return null;
    cents += n;
  }
  return exactAmount(cents);
}

/** Show confirmed contract values by course start, independently of invoice receipts. */
export default function RevenueForecast({
  actor,
  zone,
  preferredCurrency,
  compact = false,
  reportPeriod,
}: {
  actor: string;
  zone: string;
  preferredCurrency?: CurrencyCode;
  compact?: boolean;
  reportPeriod?: { from: string; until: string };
}) {
  const { t, i18n } = useTranslation("analytics");
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const report = forecastPeriodSchema.safeParse(reportPeriod);
  const [window, setWindow] = useState<ForecastWindow | "report">(
    report.success ? "report" : "90",
  );
  const [potential, setPotential] = useState(compact);
  const [forecastYear, setForecastYear] = useState(
    () => DateTime.now().setZone(zone).year + 1,
  );
  const [selectedCurrency, setCurrency] = useState<CurrencyCode>();
  const now = DateTime.now().setZone(zone);
  const period =
    window === "report" && report.success
      ? report.data
      : forecastPeriod(window === "report" ? "90" : window, forecastYear, now);
  const through = DateTime.fromISO(period.until, { zone: "UTC" })
    .minus({ days: 1 })
    .toISODate();
  // One snapshot for both columns. Probability 1 means every remaining
  // position is filled, with no discount on the accepted commitments.
  const forecast = useQuery(
    forecastQuery(
      actor,
      period,
      potential ? 1 : 0,
      Boolean(period.from && period.until),
      potential ? undefined : "confirmed",
    ),
  );
  const data = forecast.isSuccess ? forecast.data : undefined;
  const compare =
    potential && data?.gross_authorized && data.pipeline_probability === 1;
  const currencies = currencyCodes.filter((code) =>
    data?.months.some((month) => month.currency === code),
  );
  const activeCurrency =
    selectedCurrency && currencies.includes(selectedCurrency)
      ? selectedCurrency
      : preferredCurrency && currencies.includes(preferredCurrency)
        ? preferredCurrency
        : (currencies[0] ?? "EUR");
  const months = (data?.months ?? []).filter(
    ({ currency }) => currency === activeCurrency,
  );
  const { format } = new Intl.NumberFormat(locale, {
    style: "currency",
    currency: activeCurrency,
  });
  const date = new Intl.DateTimeFormat(locale, {
    month: "short",
    year: "2-digit",
    timeZone: "UTC",
  });
  const labels = months.map(({ month }) =>
    date.format(new Date(`${month}T00:00:00Z`)),
  );
  const costs: ChartSeries = {
    name: t("confirmedCosts"),
    tone: "future",
    values: months.map((row) => row.accepted_lecturer_cost),
  };
  const gross: ChartSeries = {
    name: t("revenueConfirmed"),
    tone: "past",
    values: months.map((row) => row.accepted_gross_known),
  };
  const margin: ChartSeries = {
    name: t("confirmedPlatformMargin"),
    tone: "open",
    values: months.map((row) => row.accepted_margin_known),
  };
  const series = data?.gross_authorized ? [gross, costs] : [costs];
  const unknownGross = months.reduce(
    (sum, row) => sum + (row.unknown_gross_claims ?? 0),
    0,
  );
  const currencyAssignments = months.every(
    ({ confirmed_count }) => confirmed_count !== undefined,
  )
    ? months.reduce((sum, row) => sum + (row.confirmed_count ?? 0), 0)
    : undefined;
  const unpriced = months.reduce(
    (sum, row) => sum + (row.unpriced_internal_count ?? 0),
    0,
  );
  const table = { labels, format, month: t("month"), title: t("data") };
  const assignmentCount =
    data?.confirmed_assignment_count ?? currencyAssignments;
  const number = new Intl.NumberFormat(locale);
  const countItems = [
    ...(data?.confirmed_course_count === undefined
      ? []
      : [
          {
            label: t("confirmedCourseCount"),
            value: number.format(data.confirmed_course_count),
          },
        ]),
    ...(assignmentCount === undefined
      ? []
      : [
          {
            label:
              data?.confirmed_assignment_count === undefined
                ? t("confirmedAssignmentCurrencyCount", {
                    currency: activeCurrency,
                  })
                : t("confirmedAssignmentCount"),
            value: number.format(assignmentCount),
          },
        ]),
  ];
  const open: ChartSeries = {
    name: t("openVolume"),
    tone: "future",
    values: months.map((row) => row.pipeline_gross_known),
  };
  const openMargin: ChartSeries = {
    name: t("openProfit"),
    tone: "future",
    values: months.map((row) => row.pipeline_margin_known ?? null),
  };
  function combined(
    name: string,
    base: ChartSeries,
    extra: ChartSeries,
  ): ChartSeries {
    return {
      name,
      tone: "open",
      values: base.values.map((value, i) =>
        total([value, extra.values[i] ?? null]),
      ),
    };
  }
  const scenarios = compare
    ? [
        combined(t("possibleProfit"), margin, openMargin),
        combined(t("possibleRevenue"), gross, open),
        openMargin,
        open,
      ]
    : [];
  const incomplete = months.some(
    (row) =>
      row.pipeline_margin_unknown_positions ||
      row.pipeline_cost_unknown_positions ||
      row.pipeline_margin_known == null ||
      row.pipeline_gross_known == null,
  );
  function readings(items: ChartSeries[]) {
    return items.map(({ name, values }) => {
      const amount = total(values);
      return {
        label: name,
        value: amount === null ? t("notAvailable") : format(amount),
      };
    });
  }
  const moneyItems = readings(
    data?.gross_authorized ? [margin, gross, costs] : [costs],
  );
  const windowLabel = (range: ForecastWindow) =>
    range === "currentQuarter"
      ? t("currentQuarter")
      : range === "currentYear"
        ? t("currentYear")
        : range === "nextYear"
          ? t("nextCalendarYear")
          : range === "year"
            ? t("calendarYear")
            : range === "quarter"
              ? t("nextCalendarQuarter")
              : t("forecastDays", { count: Number(range) });

  return (
    <section
      className={`panel finance-forecast-overview${data?.gross_authorized && months.length > 0 ? " finance-forecast-with-margin" : ""}`}
    >
      <div className="analytics-section-heading">
        <h2>{t(compare ? "financeComparison" : "financeForecast")}</h2>
        <div className="analytics-filters finance-forecast-filters">
          {(data?.gross_authorized ||
            (!data && potential) ||
            forecast.isError) && (
            <Field id="forecast-mode" label={t("forecastMode")}>
              <select
                value={potential ? "possible" : "confirmed"}
                onChange={(event) =>
                  setPotential(event.target.value === "possible")
                }
              >
                <option value="confirmed">{t("financeForecast")}</option>
                <option value="possible">{t("financeComparison")}</option>
              </select>
            </Field>
          )}
          <Field id="analytics-forecast-window" label={t("forecastWindow")}>
            <select
              value={window}
              onChange={(event) =>
                setWindow(event.target.value as ForecastWindow | "report")
              }
            >
              {report.success && (
                <option value="report">{t("reportWindow")}</option>
              )}
              {(
                [
                  "30",
                  "60",
                  "90",
                  "currentQuarter",
                  "quarter",
                  "currentYear",
                  "nextYear",
                  "year",
                ] as const
              ).map((range) => (
                <option value={range} key={range}>
                  {windowLabel(range)}
                </option>
              ))}
            </select>
          </Field>
          {window === "year" && (
            <Field id="analytics-forecast-year" label={t("forecastYear")}>
              <select
                value={forecastYear}
                onChange={(event) =>
                  setForecastYear(Number(event.target.value))
                }
              >
                {Array.from(
                  { length: 20 },
                  (_, index) => now.year + index - 10,
                ).map((year) => (
                  <option key={year} value={year}>
                    {year}
                  </option>
                ))}
              </select>
            </Field>
          )}
          {currencies.length > 1 && (
            <Field id="finance-forecast-currency" label={t("forecastCurrency")}>
              <select
                value={activeCurrency}
                onChange={(event) =>
                  setCurrency(event.target.value as CurrencyCode)
                }
              >
                {currencies.map((code) => (
                  <option key={code}>{code}</option>
                ))}
              </select>
            </Field>
          )}
        </div>
      </div>
      {reportPeriod && !report.success && (
        <p className="analytics-muted">{t("separatePeriod")}</p>
      )}
      {period.from && through && (
        <p className="finance-forecast-period muted">
          {reportDateLabel({ from: period.from, through }, locale)}
          {currencies.length > 0 && ` · ${activeCurrency}`}
        </p>
      )}
      {forecast.isPending && <Loading />}
      {forecast.isError && <ErrorState retry={() => void forecast.refetch()} />}
      {data &&
        (months.length > 0 ? (
          <>
            <Totals items={[...moneyItems, ...countItems]} />
            {compare && (
              <div className="finance-potential">
                <h3>{t("fullOccupancy")}</h3>
                <Totals items={readings(scenarios)} />
                <p className="analytics-muted">{t("potentialBasis")}</p>
                {incomplete && (
                  <p className="finance-incomplete">{t("partialPotential")}</p>
                )}
              </div>
            )}
            {potential && data.gross_authorized && !compare && (
              <p role="status">{t("potentialUnavailable")}</p>
            )}
            <p className="analytics-muted">{t("confirmedForecastBasis")}</p>
            {data.gross_authorized && (
              <p className="analytics-muted">{t("confirmedMarginBasis")}</p>
            )}
            {data.confirmed_course_count !== undefined &&
              currencies.length > 1 && (
                <p className="analytics-muted">{t("confirmedCountScope")}</p>
              )}
            {unpriced > 0 && (
              <p className="analytics-muted">
                {t("internalRevenueMissing", { count: unpriced })}
              </p>
            )}
            {unknownGross > 0 && (
              <p className="analytics-muted">
                {t("unknownGross", { count: unknownGross })}
              </p>
            )}
            {!compact && (
              <>
                <ChartKey series={series} />{" "}
                <BarChart labels={labels} series={series} format={format} />
              </>
            )}
            <ChartTable
              {...table}
              series={
                data.gross_authorized
                  ? [...series, margin, ...scenarios]
                  : series
              }
            />
          </>
        ) : (
          <p className="analytics-muted">{t("emptyScenario")}</p>
        ))}
    </section>
  );
}
