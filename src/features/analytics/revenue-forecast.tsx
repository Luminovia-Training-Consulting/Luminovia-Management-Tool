/** Read-only outlook for confirmed work, scoped by the existing forecast RPC. */
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { DateTime } from "luxon";
import { useTranslation } from "react-i18next";
import { ErrorState, Field, Loading } from "../../components/common";
import { ResultFilter } from "../../components/result-filter";
import { currencyCodes, type CurrencyCode } from "../../lib/currencies";
import { forecastQuery } from "../workbench/finance-api";
import { BarChart, ChartKey, ChartTable, type ChartSeries } from "./charts";
import { Totals } from "./report-ui";
import { forecastPeriod, type ForecastWindow } from "./period";

/** A missing amount is unavailable; a genuine zero stays visible. */
function total(values: ChartSeries["values"]) {
  let cents = 0;
  for (const value of values) {
    if (value === null) return null;
    cents += Math.round(value * 100);
  }
  return cents / 100;
}

/** Show confirmed contract values by course start, independently of invoice receipts. */
export default function RevenueForecast({
  actor,
  zone,
  preferredCurrency,
  compact = false,
}: {
  actor: string;
  zone: string;
  preferredCurrency?: CurrencyCode;
  compact?: boolean;
}) {
  const { t, i18n } = useTranslation("analytics");
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const [window, setWindow] = useState<ForecastWindow>("90");
  const [forecastYear, setForecastYear] = useState(
    () => DateTime.now().setZone(zone).year + 1,
  );
  const [selectedCurrency, setCurrency] = useState<CurrencyCode>();
  const now = DateTime.now().setZone(zone);
  const windowPeriod = forecastPeriod(window, forecastYear, now);
  const today = now.toISODate() ?? "";
  const period = {
    ...windowPeriod,
    from:
      window !== "year" && windowPeriod.from < today
        ? today
        : windowPeriod.from,
  };
  // The RPC still supports explicit scenarios for operating tools. The finance
  // outlook always requests confirmed work and never displays pipeline values.
  const forecast = useQuery(
    forecastQuery(
      actor,
      period,
      0,
      Boolean(period.from && period.until),
      "confirmed",
    ),
  );
  const data = forecast.isSuccess ? forecast.data : undefined;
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
    tone: "past",
    values: months.map((row) => row.accepted_margin_known),
  };
  const series = data?.gross_authorized ? [gross, costs] : [costs];
  const unknownGross = months.reduce(
    (sum, row) => sum + (row.unknown_gross_claims ?? 0),
    0,
  );
  const confirmed = months.reduce(
    (sum, row) => sum + (row.confirmed_count ?? 0),
    0,
  );
  const internal = months.reduce(
    (sum, row) => sum + (row.internal_count ?? 0),
    0,
  );
  const unpriced = months.reduce(
    (sum, row) => sum + (row.unpriced_internal_count ?? 0),
    0,
  );
  const table = { labels, format, month: t("month"), title: t("data") };
  const totals = (items: ChartSeries[]) =>
    items.map(({ name, values }) => {
      const amount = total(values);
      return {
        label: name,
        value: amount === null ? t("notAvailable") : format(amount),
      };
    });
  const windowLabel = (range: ForecastWindow) =>
    range === "year"
      ? t("calendarYear")
      : range === "quarter"
        ? t("nextCalendarQuarter")
        : t("forecastDays", { count: Number(range) });

  return (
    <section className={compact ? "panel finance-forecast-overview" : "panel"}>
      <h2>{t("financeForecast")}</h2>
      <div className="result-tools">
        <p className="result-filter-context">
          {window === "year" ? forecastYear : windowLabel(window)}
          {currencies.length > 0 && ` · ${activeCurrency}`}
        </p>
        <ResultFilter label={t("forecastOptions")}>
          <div className="analytics-filters">
            <Field id="analytics-forecast-window" label={t("forecastWindow")}>
              <select
                value={window}
                onChange={(event) =>
                  setWindow(event.target.value as ForecastWindow)
                }
              >
                {(["30", "60", "90", "quarter", "year"] as const).map(
                  (range) => (
                    <option value={range} key={range}>
                      {windowLabel(range)}
                    </option>
                  ),
                )}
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
                    { length: 10 },
                    (_, index) => now.year + index,
                  ).map((year) => (
                    <option key={year} value={year}>
                      {year}
                    </option>
                  ))}
                </select>
              </Field>
            )}
            {currencies.length > 1 && (
              <Field
                id="finance-forecast-currency"
                label={t("forecastCurrency")}
              >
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
        </ResultFilter>
      </div>
      <p className="analytics-muted">{t("confirmedForecastBasis")}</p>
      {forecast.isPending && <Loading />}
      {forecast.isError && <ErrorState retry={() => void forecast.refetch()} />}
      {data &&
        (months.length > 0 ? (
          <>
            <Totals items={totals(series)} />
            {months.some((row) => row.confirmed_count !== undefined) && (
              <p>{t("confirmedFinanceCount", { confirmed, internal })}</p>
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
            <ChartTable {...table} series={series} />
            {data.gross_authorized && (
              <details className="analytics-data">
                <summary>{t("platformMargin")}</summary>
                <Totals items={totals([margin])} />
                <p className="analytics-muted">{t("confirmedMarginBasis")}</p>
                <ChartTable
                  {...table}
                  title={t("marginData")}
                  series={[margin]}
                />
              </details>
            )}
          </>
        ) : (
          <p className="analytics-muted">{t("emptyScenario")}</p>
        ))}
    </section>
  );
}
