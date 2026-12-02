import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { DateTime } from "luxon";
import { useTranslation } from "react-i18next";
import { ErrorState, Field, Loading } from "../../components/common";
import { currencyCodes, type CurrencyCode } from "../../lib/currencies";
import { forecastQuery } from "../workbench/finance-api";
import {
  BarChart,
  ChartKey,
  ChartTable,
  LineChart,
  type ChartSeries,
} from "./charts";
import { ScenarioProbability, Totals } from "./report-ui";
import { forecastPeriod, type ForecastWindow } from "./period";

function total(values: ChartSeries["values"]) {
  let cents = 0;
  for (const value of values) {
    if (value === null) return null;
    cents += Math.round(value * 100);
  }
  return cents / 100;
}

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
  const [probability, setProbability] = useState(0.5);
  const [window, setWindow] = useState<ForecastWindow>("90");
  const [forecastYear, setForecastYear] = useState(
    () => DateTime.now().setZone(zone).year + 1,
  );
  const [selectedCurrency, setCurrency] = useState<CurrencyCode>();
  const now = DateTime.now().setZone(zone);
  const period = forecastPeriod(window, forecastYear, now);
  const forecast = useQuery(
    forecastQuery(
      actor,
      period,
      probability,
      Boolean(period.from && period.until),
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
  const gross: ChartSeries[] = data?.gross_authorized
    ? [
        {
          name: t("revenueConfirmed"),
          tone: "past",
          values: months.map((row) => row.accepted_gross_known),
        },
        {
          name: t("scenarioGross"),
          tone: "open",
          values: months.map((row) => row.pipeline_gross_known),
        },
        {
          name: t("revenueExpected"),
          tone: "future",
          values: months.map(
            ({
              accepted_gross_known: confirmed,
              pipeline_gross_known: open,
            }) =>
              confirmed === null || open === null
                ? null
                : total([confirmed, open]),
          ),
        },
      ]
    : [];
  const costs: ChartSeries[] = [
    {
      name: t("confirmedCosts"),
      tone: "past",
      values: months.map((row) => row.accepted_lecturer_cost),
    },
    {
      name: t("scenarioFees"),
      tone: "future",
      values: months.map((row) =>
        data?.pipeline_probability === 0 ? 0 : row.pipeline_lecturer_cost_known,
      ),
    },
  ];
  const margin: ChartSeries[] =
    data?.gross_authorized && months.length > 0
      ? [
          {
            name: t("confirmedPlatformMargin"),
            tone: "past",
            values: months.map((row) => row.accepted_margin_known),
          },
        ]
      : [];
  if (
    margin.length > 0 &&
    months.every((row) => row.pipeline_margin_known !== undefined)
  ) {
    margin.push({
      name: t("scenarioPlatformMargin"),
      tone: "open",
      values: months.map((row) => row.pipeline_margin_known ?? null),
    });
  }
  const unpricedMargin = months.reduce(
    (sum, row) => sum + (row.pipeline_margin_unknown_positions ?? 0),
    0,
  );
  const unknownCosts = months.reduce(
    (sum, row) => sum + row.pipeline_cost_unknown_positions,
    0,
  );
  const unknownGross = months.reduce(
    (sum, row) => sum + (row.unknown_gross_claims ?? 0),
    0,
  );
  const table = { labels, format, month: t("month"), title: t("data") };
  const totals = (series: ChartSeries[]) =>
    series.map(({ name, values }) => {
      const amount = total(values);
      return {
        label: name,
        value: amount === null ? t("notAvailable") : format(amount),
      };
    });

  const forecastWindowLabel = (range: ForecastWindow) =>
    range === "year"
      ? t("calendarYear")
      : range === "quarter"
        ? t("nextCalendarQuarter")
        : t("forecastDays", { count: Number(range) });
  const filters = (
    <div className="analytics-filters">
      <ScenarioProbability value={probability} onChange={setProbability} />
      <Field id="analytics-forecast-window" label={t("forecastWindow")}>
        <select
          value={window}
          onChange={(event) => setWindow(event.target.value as ForecastWindow)}
        >
          {(["30", "60", "90"] as const).map((count) => (
            <option value={count} key={count}>
              {forecastWindowLabel(count)}
            </option>
          ))}
          <option value="quarter">{forecastWindowLabel("quarter")}</option>
          <option value="year">{forecastWindowLabel("year")}</option>
        </select>
      </Field>
      {window === "year" && (
        <Field id="analytics-forecast-year" label={t("forecastYear")}>
          <select
            value={forecastYear}
            onChange={(event) => setForecastYear(Number(event.target.value))}
          >
            {Array.from({ length: 10 }, (_, index) => now.year + index).map(
              (year) => (
                <option key={year} value={year}>
                  {year}
                </option>
              ),
            )}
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
  );
  const marginDetails = data && margin.length > 0 && (
    <>
      <Totals items={totals(margin)} />
      <p className="analytics-muted">{t("platformMarginBasis")}</p>
      {!compact && unknownGross > 0 && (
        <p className="analytics-muted">
          {t("unknownGross", { count: unknownGross })}
        </p>
      )}
      {data.pipeline_probability > 0 && unpricedMargin > 0 && (
        <p className="analytics-muted">
          {t("unknownPipelineMargin", { count: unpricedMargin })}
        </p>
      )}
      {!compact && (
        <>
          <ChartKey series={margin} />
          <LineChart labels={labels} series={margin} format={format} />
          <ChartTable {...table} series={margin} />
        </>
      )}
    </>
  );

  return (
    <section className={compact ? "panel finance-forecast-overview" : "panel"}>
      <h2>
        {compact
          ? t(gross.length ? "revenueForecast" : "financeForecast")
          : t("scenario")}
      </h2>
      {!compact && (
        <>
          <p className="analytics-muted">{t("scenarioBasis")}</p>
          {filters}
        </>
      )}
      {forecast.isPending && <Loading />}
      {forecast.isError && <ErrorState retry={() => void forecast.refetch()} />}
      {data &&
        (months.length ? (
          <>
            {gross.length > 0 && (
              <section
                className={compact ? "finance-forecast-primary" : undefined}
              >
                {!compact && <h3>{t("revenueForecast")}</h3>}
                <Totals
                  items={totals(
                    compact
                      ? [...gross.slice(-1), ...gross.slice(0, -1)]
                      : gross,
                  )}
                />
                <p className="analytics-muted">
                  {t(
                    compact
                      ? "revenueForecastTimingShort"
                      : "revenueForecastTiming",
                  )}
                </p>
                {!compact && (
                  <>
                    <ChartKey series={gross} />
                    <LineChart labels={labels} series={gross} format={format} />
                    <ChartTable {...table} series={gross} />
                  </>
                )}
                {unknownGross > 0 && (
                  <p className="analytics-muted">
                    {t("unknownGross", { count: unknownGross })}
                  </p>
                )}
              </section>
            )}
            {!compact && margin.length > 0 && (
              <section>
                <h3>{t("platformMargin")}</h3>
                {marginDetails}
              </section>
            )}
            {(!compact || !gross.length) && (
              <section>
                <h3>{t("forecastCosts")}</h3>
                <Totals items={totals(costs)} />
                {!compact && (
                  <>
                    <ChartKey series={costs} />
                    <BarChart labels={labels} series={costs} format={format} />
                    <ChartTable {...table} series={costs} />
                  </>
                )}
                {data.pipeline_probability > 0 && unknownCosts > 0 && (
                  <p className="analytics-muted">
                    {t("unknownPipeline", { count: unknownCosts })}
                  </p>
                )}
              </section>
            )}
          </>
        ) : (
          <p className="analytics-muted">{t("emptyScenario")}</p>
        ))}
      {compact && (
        <div className="finance-forecast-options">
          <details>
            <summary>
              {t("forecastOptions")}
              <span>
                {window === "year" ? forecastYear : forecastWindowLabel(window)}
                {" · "}
                {new Intl.NumberFormat(locale, { style: "percent" }).format(
                  probability,
                )}
                {currencies.length > 1 && ` · ${activeCurrency}`}
              </span>
            </summary>
            {filters}
            <p className="analytics-muted">{t("scenarioBasis")}</p>
          </details>
          {margin.length > 0 && (
            <details>
              <summary>{t("platformMargin")}</summary>
              {marginDetails}
            </details>
          )}
        </div>
      )}
    </section>
  );
}
