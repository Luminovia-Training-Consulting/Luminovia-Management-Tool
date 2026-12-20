/** Department-level access is checked by FinanceWorkspace. Native reads authorise each report. */
import {
  useEffect,
  useMemo,
  useState,
  type FormEvent,
  type ReactNode,
} from "react";
import {
  useInfiniteQuery,
  useQuery,
  type InfiniteData,
  type UseInfiniteQueryResult,
} from "@tanstack/react-query";
import { DateTime } from "luxon";
import { Link, useLocation } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { dateTimeRange, money, validZone } from "../../lib/dates";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { useOnline } from "../../lib/online";
import { profileQuery } from "../../lib/queries";
import { canRetryNextPage } from "../../lib/paged-read";
import { ChartKey, LineChart, type ChartSeries } from "./charts";
import {
  staffLecturerFinanceAccountsQuery,
  staffLecturerFinanceAssignmentsQuery,
  staffLecturerFinanceReportQuery,
} from "./lecturer-finance-api";
import { LecturerFinanceExport } from "./lecturer-finance-export";
import {
  lecturerFinanceNavigation,
  type LecturerFinanceNavigation,
} from "./lecturer-finance-navigation";
import {
  visibleLecturerFinance,
  visibleLecturerFinanceAssignments,
  type StaffLecturerFinanceAccount,
  type StaffLecturerFinanceAssignmentPage,
  type StaffLecturerFinanceReport,
} from "./lecturer-finance-schema";
import {
  analyticsPreset,
  analyticsUntil,
  reportDateLabel,
  type AnalyticsPeriod,
  type AnalyticsPreset,
} from "./period";
import { PeriodForm, ReportingPeriodSelect, Totals } from "./report-ui";
import "./lecturer-finance-i18n";
import "./lecturer-finance.css";

/** Use a native table for exact monthly values and let its region scroll on narrow screens. */
function MonthlyTable({
  label,
  headings,
  children,
}: {
  label: string;
  headings: string[];
  children: ReactNode;
}) {
  return (
    <details className="analytics-data">
      <summary>{label}</summary>
      <div
        className="analytics-scroll"
        tabIndex={0}
        role="region"
        aria-label={label}
      >
        <table>
          <thead>
            <tr>
              {headings.map((heading) => (
                <th scope="col" key={heading}>
                  {heading}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>{children}</tbody>
        </table>
      </div>
    </details>
  );
}

/** Display totals by original currency and an on-demand monthly comparison. */
function LecturerFinanceData({
  report,
}: {
  report: StaffLecturerFinanceReport;
}) {
  const { t, i18n } = useTranslation("lecturerFinance");
  const [chosenCurrency, chooseCurrency] = useState("");
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const { totals, months } = report;
  const number = new Intl.NumberFormat(locale);
  const hours = new Intl.NumberFormat(locale, {
    style: "unit",
    unit: "hour",
    maximumFractionDigits: 2,
  });
  const moneyText = (value: string | null, currency: string) =>
    value === null ? "–" : money(Number(value), currency, locale);
  const curr =
    totals.currencies.find((value) => value.currency === chosenCurrency) ??
    totals.currencies[0];
  const monthLabels = months.map(({ month }) =>
    DateTime.fromISO(month, { zone: "UTC", locale }).toFormat("LLL yyyy"),
  );
  const monthlyCurrency = months.map(({ currencies }) =>
    currencies.find(({ currency }) => currency === curr?.currency),
  );
  const monetary = [
    { key: "confirmed_fee", label: t("fees") },
    { key: "invoiced", label: t("invoiced") },
    { key: "paid", label: t("paid") },
    { key: "outstanding", label: t("outstanding") },
    ...(report.can_gross
      ? ([
          { key: "gross", label: t("gross") },
          { key: "platform", label: t("platform") },
        ] as const)
      : []),
  ] as const;
  const series: ChartSeries[] = [
    {
      name: t("fees"),
      tone: "past",
      values: monthlyCurrency.map((row) =>
        row ? Number(row.confirmed_fee) : null,
      ),
    },
    {
      name: t("invoiced"),
      tone: "open",
      values: monthlyCurrency.map((row) => (row ? Number(row.invoiced) : null)),
    },
    {
      name: t("paid"),
      tone: "future",
      values: monthlyCurrency.map((row) => (row ? Number(row.paid) : null)),
    },
  ];
  const countText = (value: number | null | undefined) =>
    value == null ? "–" : number.format(value);

  return (
    <>
      <section className="panel" aria-labelledby="lecturer-monthly-workload">
        <h3 id="lecturer-monthly-workload">{t("monthlyWorkload")}</h3>
        <Totals
          items={[
            {
              label: t("assignments"),
              value: number.format(totals.assignments),
            },
            { label: t("sessions"), value: number.format(totals.sessions) },
            {
              label: t("teachingTime"),
              value: hours.format(totals.teaching_minutes / 60),
            },
          ]}
        />
        <MonthlyTable
          label={t("monthlyTeaching")}
          headings={[
            t("month"),
            t("assignments"),
            t("sessions"),
            t("teachingTime"),
          ]}
        >
          {months.map((row, i) => (
            <tr key={row.month}>
              <th scope="row">{monthLabels[i]}</th>
              <td>{number.format(row.assignments)}</td>
              <td>{number.format(row.sessions)}</td>
              <td>{hours.format(row.teaching_minutes / 60)}</td>
            </tr>
          ))}
        </MonthlyTable>
      </section>
      {totals.currencies.map((entry) => (
        <section
          key={entry.currency}
          className="panel"
          aria-label={t("currencyTotals", { currency: entry.currency })}
        >
          <h3>{t("currencyTotals", { currency: entry.currency })}</h3>
          <Totals
            items={[
              ...monetary.map(({ key, label }) => ({
                label,
                value: moneyText(entry[key], entry.currency),
              })),
              {
                label: t("invoices"),
                value: number.format(entry.invoice_count),
              },
              ...(report.can_gross
                ? [
                    {
                      label: t("missingGross"),
                      value: countText(entry.missing_gross),
                    },
                  ]
                : []),
            ]}
          />
        </section>
      ))}
      {curr && (
        <section className="panel">
          <div className="analytics-section-heading">
            <h3>{t("trends")}</h3>
            {totals.currencies.length > 1 && (
              <Field id="lecturer-trend-currency" label={t("trendCurrency")}>
                <select
                  value={curr.currency}
                  onChange={(event) => chooseCurrency(event.target.value)}
                >
                  {totals.currencies.map(({ currency }) => (
                    <option key={currency}>{currency}</option>
                  ))}
                </select>
              </Field>
            )}
          </div>
          <ChartKey series={series} />
          <LineChart
            labels={monthLabels}
            series={series}
            format={(value) => money(value, curr.currency, locale)}
          />
          <MonthlyTable
            label={t("monthlyFinance", { currency: curr.currency })}
            headings={[
              t("month"),
              ...monetary.map(({ label }) => label),
              t("invoices"),
              ...(report.can_gross ? [t("missingGross")] : []),
            ]}
          >
            {months.map(({ month }, index) => {
              const entry = monthlyCurrency[index];
              return (
                <tr key={month}>
                  <th scope="row">{monthLabels[index]}</th>
                  {monetary.map(({ key }) => (
                    <td key={key}>
                      {moneyText(entry?.[key] ?? null, curr.currency)}
                    </td>
                  ))}
                  <td>{countText(entry?.invoice_count)}</td>
                  {report.can_gross && (
                    <td>{countText(entry?.missing_gross)}</td>
                  )}
                </tr>
              );
            })}
          </MonthlyTable>
        </section>
      )}
    </>
  );
}

/** Load named assignment pages independently of monthly reporting and keep their money basis explicit. */
function LecturerFinanceAssignments({
  assignments,
  zone,
  allowGross,
  navigation,
}: {
  assignments: UseInfiniteQueryResult<
    InfiniteData<StaffLecturerFinanceAssignmentPage>
  >;
  zone: string;
  allowGross: boolean;
  navigation: LecturerFinanceNavigation | null;
}) {
  const { t, i18n } = useTranslation("lecturerFinance");
  // A denied refresh supersedes retained pages. A transient next-page error
  // leaves prior records available while the viewer retries that page.
  const retryNext = canRetryNextPage(assignments);
  const unavailable = assignments.isError && !retryNext;
  const pages = useMemo(
    () =>
      unavailable
        ? []
        : (assignments.data?.pages.map((page) =>
            visibleLecturerFinanceAssignments(page, allowGross),
          ) ?? []),
    [assignments.data, allowGross, unavailable],
  );
  const summary = pages[0]?.summary;
  // A null missing-count is the native redaction marker, including when a
  // previously cached browser capability still says gross values were allowed.
  const canShowMissingGross =
    allowGross &&
    summary?.currencies.some((entry) => entry.missing_gross !== null);
  const items = pages.flatMap((page) => page.items);
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const number = new Intl.NumberFormat(locale);
  const hours = new Intl.NumberFormat(locale, {
    style: "unit",
    unit: "hour",
    maximumFractionDigits: 2,
  });
  const moneyText = (value: string, currency: string) =>
    money(Number(value), currency, locale);

  return (
    <section className="panel" aria-labelledby="lecturer-assignment-title">
      <h3 id="lecturer-assignment-title">{t("assignmentDetails")}</h3>
      {assignments.isPending && <Loading />}
      {unavailable && (
        <ErrorState
          error={assignments.error}
          retry={() => void assignments.refetch()}
        />
      )}
      {summary && summary.assignments > 0 && (
        <>
          <p className="analytics-muted">{t("assignmentBasis")}</p>
          <div className="lecturer-finance-assignment-counts">
            <Totals
              items={[
                {
                  label: t("assignmentCount"),
                  value: number.format(summary.assignments),
                },
                {
                  label: t("upcoming"),
                  value: number.format(summary.upcoming),
                },
                {
                  label: t("in_progress"),
                  value: number.format(summary.in_progress),
                },
                {
                  label: t("completed"),
                  value: number.format(summary.completed),
                },
              ]}
            />
          </div>
          {summary.currencies.map((entry) => (
            <Totals
              key={entry.currency}
              items={[
                {
                  label: t("assignmentFeeTotal", { currency: entry.currency }),
                  value: moneyText(entry.confirmed_fee, entry.currency),
                },
                ...(entry.gross === null
                  ? []
                  : [
                      {
                        label: t("assignmentGross"),
                        value: moneyText(entry.gross, entry.currency),
                      },
                    ]),
                ...(entry.platform === null
                  ? []
                  : [
                      {
                        label: t("assignmentPlatform"),
                        value: moneyText(entry.platform, entry.currency),
                      },
                    ]),
                ...(entry.missing_gross
                  ? [
                      {
                        label: t("missingGross"),
                        value: number.format(entry.missing_gross),
                      },
                    ]
                  : []),
              ]}
            />
          ))}
        </>
      )}
      {assignments.isSuccess && !items.length && (
        <Notice>{t("emptyAssignments")}</Notice>
      )}
      {items.length > 0 && (
        <ul className="lecturer-finance-assignment-list">
          {items.map((item) => (
            <li key={item.claim_id}>
              <div className="analytics-section-heading">
                <h4>
                  {item.job_id ? (
                    <Link
                      className="text-link"
                      state={
                        navigation ? { lecturerFinance: navigation } : undefined
                      }
                      to={`/jobs/${item.job_id}`}
                    >
                      {item.title}
                    </Link>
                  ) : (
                    item.title
                  )}
                </h4>
                <span className="badge">{t(item.state)}</span>
              </div>
              <p>{dateTimeRange(item.starts_at, item.ends_at, locale, zone)}</p>
              <p className="analytics-muted">
                {t("assignmentWorkload", {
                  sessions: t("translation:sessionCount", {
                    count: item.sessions,
                  }),
                  hours: hours.format(item.teaching_minutes / 60),
                })}
              </p>
              {item.company_internal && <p>{t("internalBilling")}</p>}
              {(!item.company_internal || item.gross !== null) && (
                <>
                  <dl className="lecturer-finance-assignment-amounts">
                    <div>
                      <dt>{t("assignmentFee")}</dt>
                      <dd>{moneyText(item.confirmed_fee, item.currency)}</dd>
                    </div>
                    {(item.gross !== null || canShowMissingGross) && (
                      <div>
                        <dt>{t("assignmentGross")}</dt>
                        <dd>
                          {item.gross === null
                            ? t("amountNotRecorded")
                            : moneyText(item.gross, item.currency)}
                        </dd>
                      </div>
                    )}
                    {(item.platform !== null || canShowMissingGross) && (
                      <div>
                        <dt>{t("assignmentPlatform")}</dt>
                        <dd>
                          {item.platform === null
                            ? t("amountNotRecorded")
                            : moneyText(item.platform, item.currency)}
                        </dd>
                      </div>
                    )}
                  </dl>
                  {!item.fee_in_period && (
                    <p className="analytics-muted">{t("outsidePeriodFee")}</p>
                  )}
                </>
              )}
            </li>
          ))}
        </ul>
      )}
      {retryNext && (
        <ErrorState
          error={assignments.error}
          retry={() => void assignments.fetchNextPage()}
        />
      )}
      {!unavailable && !retryNext && assignments.hasNextPage && (
        <Button
          type="button"
          variant="secondary"
          disabled={assignments.isFetching}
          onClick={() => void assignments.fetchNextPage()}
        >
          {t(
            assignments.isFetchingNextPage
              ? "loadingAssignments"
              : "moreAssignments",
          )}
        </Button>
      )}
    </section>
  );
}

/** Load the account picker on entry and request financial data only for an explicitly selected account. */
export default function LecturerFinance({
  actor,
  boundary,
  allowGross,
  onReady,
}: {
  actor: string;
  boundary: string | null;
  allowGross: boolean;
  onReady: () => void;
}) {
  const { t, i18n } = useTranslation("lecturerFinance");
  const { t: analytics } = useTranslation("analytics");
  const { state } = useLocation();
  const [restored] = useState(() => {
    const selection = lecturerFinanceNavigation(
      state?.lecturerFinance,
      actor,
      boundary,
    );
    return selection && analyticsUntil(selection) ? selection : null;
  });
  const online = useOnline();
  // The shell already owns the profile request. Subscribe here without a second network read.
  const profile = useQuery({ ...profileQuery(actor), enabled: false });
  const [search, setSearch] = useState(() => restored?.search ?? "");
  const [account, setAccount] = useState<
    StaffLecturerFinanceAccount | undefined
  >(() => (restored ? { id: restored.lecturer, display_name: "" } : undefined));
  const [preset, setPreset] = useState<AnalyticsPreset>("around");
  const [customPeriod, setCustomPeriod] = useState<AnalyticsPeriod | null>(
    () =>
      restored ? { from: restored.from, through: restored.through } : null,
  );
  const [choosingCustomDates, setChoosingCustomDates] = useState(
    restored !== null,
  );
  useEffect(onReady, [onReady]);
  const profileZone = profile.data?.time_zone ?? "UTC";
  const period =
    customPeriod ??
    analyticsPreset(
      preset,
      DateTime.now().setZone(validZone(profileZone) ? profileZone : "UTC"),
    );
  const accounts = useQuery({
    ...staffLecturerFinanceAccountsQuery(actor, search),
    enabled: online,
  });
  const reportOptions = staffLecturerFinanceReportQuery(
    actor,
    account?.id ?? "",
    period,
  );
  const report = useQuery({
    ...reportOptions,
    enabled: online && reportOptions.enabled,
  });
  const assignmentOptions = staffLecturerFinanceAssignmentsQuery(
    actor,
    account?.id ?? "",
    period,
  );
  const assignmentPages = useInfiniteQuery({
    ...assignmentOptions,
    enabled: online && assignmentOptions.enabled,
  });
  // Both projections use the same permission. A fresh denial for one must
  // also hide the other, even if its query still holds authorised data.
  const permissionDenied =
    isDatabasePermissionDenied(report.error) ||
    isDatabasePermissionDenied(assignmentPages.error);
  // Either projection can redact gross while the other reads are still cached.
  // Older assignment responses only indicated redaction in the first summary.
  const grossVisible =
    allowGross &&
    report.data?.can_gross === true &&
    !assignmentPages.data?.pages.some(({ can_gross }) => can_gross === false) &&
    !assignmentPages.data?.pages[0]?.summary?.currencies.some(
      ({ missing_gross }) => missing_gross === null,
    );
  const visibleReport = useMemo(
    () => report.data && visibleLecturerFinance(report.data, grossVisible),
    [report.data, grossVisible],
  );
  const accountOptions = accounts.data ?? [];
  const namedAccount =
    !permissionDenied && report.isSuccess ? report.data.lecturer : account;
  // A new name search does not silently change the displayed account.
  const choices =
    namedAccount && !accountOptions.some(({ id }) => id === namedAccount.id)
      ? [namedAccount, ...accountOptions]
      : accountOptions;
  const duplicateNames = new Set(
    choices
      .filter(
        (choice, index) =>
          choices.findIndex(
            ({ display_name }) => display_name === choice.display_name,
          ) !== index,
      )
      .map(({ display_name }) => display_name),
  );
  const hasData =
    report.data &&
    (report.data.totals.assignments > 0 ||
      report.data.totals.sessions > 0 ||
      report.data.totals.teaching_minutes > 0 ||
      report.data.totals.currencies.length > 0);

  function applySearch(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setSearch(
      String(new FormData(event.currentTarget).get("search") ?? "").trim(),
    );
  }

  if (!online) return <Notice>{t("offline")}</Notice>;
  return (
    <div className="lecturer-finance">
      <section className="panel" aria-labelledby="lecturer-finance-title">
        <div className="analytics-section-heading">
          <div>
            <h2 id="lecturer-finance-title">{t("title")}</h2>
            <p className="analytics-muted">{t("intro")}</p>
          </div>
          <Link className="text-link" to="/help?topic=lecturer-finance">
            {t("help")}
          </Link>
        </div>
        <form className="lecturer-finance-search" onSubmit={applySearch}>
          <Field id="lecturer-finance-search" label={t("search")}>
            <input
              type="search"
              name="search"
              maxLength={100}
              defaultValue={search}
            />
          </Field>
          <Button
            type="submit"
            variant="secondary"
            disabled={accounts.isPending}
          >
            {t("applySearch")}
          </Button>
        </form>
        {accounts.isError ? (
          <ErrorState
            error={accounts.error}
            retry={() => void accounts.refetch()}
          />
        ) : null}
        {accounts.isPending ? <Loading /> : null}
        {accounts.isSuccess && !accountOptions.length ? (
          <Notice>{t("emptyAccounts")}</Notice>
        ) : null}
        <div className="analytics-filters">
          <Field
            id="lecturer-finance-account"
            label={t("account")}
            hint={t("accountLimit")}
          >
            <select
              value={account?.id ?? ""}
              disabled={accounts.isPending || accounts.isError}
              onChange={(event) =>
                setAccount(choices.find(({ id }) => id === event.target.value))
              }
            >
              <option value="">{t("selectAccount")}</option>
              {choices.map(({ id, display_name }) => (
                <option key={id} value={id}>
                  {duplicateNames.has(display_name)
                    ? `${display_name} · ${id.slice(0, 8)}`
                    : display_name || t("account")}
                </option>
              ))}
            </select>
          </Field>
          <ReportingPeriodSelect
            value={choosingCustomDates ? "custom" : preset}
            staff
            onChange={(value) => {
              setChoosingCustomDates(value === "custom");
              if (value === "custom") return;
              setPreset(value);
              setCustomPeriod(null);
            }}
          />
        </div>
        {choosingCustomDates && (
          <PeriodForm
            key={`${period.from}/${period.through}`}
            idPrefix="lecturer-finance"
            period={period}
            onApply={setCustomPeriod}
          />
        )}
      </section>
      {permissionDenied && (
        <ErrorState
          retry={() => {
            void report.refetch();
            void assignmentPages.refetch();
          }}
        />
      )}
      {!permissionDenied && account && report.isPending && <Loading />}
      {!permissionDenied && account && report.isError && (
        <ErrorState error={report.error} retry={() => void report.refetch()} />
      )}
      {!permissionDenied && report.isSuccess && (
        <section className="panel">
          <div className="analytics-section-heading">
            <div>
              <h3>{report.data.lecturer.display_name}</h3>
              <p>
                {reportDateLabel(
                  period,
                  i18n.resolvedLanguage ?? i18n.language,
                )}{" "}
                · {analytics("timeZone", { zone: report.data.time_zone })}
              </p>
            </div>
            {hasData && (
              <LecturerFinanceExport
                key={JSON.stringify([
                  actor,
                  boundary,
                  report.data.lecturer.id,
                  period,
                  grossVisible,
                ])}
                actor={actor}
                boundary={boundary}
                lecturer={report.data.lecturer.id}
                period={period}
                allowGross={grossVisible}
              />
            )}
          </div>
          {hasData ? (
            <details className="analytics-data">
              <summary>{t("reportBasis")}</summary>
              <div className="lecturer-finance-basis analytics-muted">
                <p>{t("basisTeaching")}</p>
                <p>{t("basisInvoices")}</p>
                <p>{t("basisCash")}</p>
                {grossVisible && <p>{t("basisGross")}</p>}
              </div>
            </details>
          ) : (
            <Notice>{t("emptyReport")}</Notice>
          )}
        </section>
      )}
      {!permissionDenied && account && (
        <LecturerFinanceAssignments
          assignments={assignmentPages}
          zone={report.data?.time_zone ?? profileZone}
          allowGross={grossVisible}
          navigation={
            boundary
              ? { actor, boundary, lecturer: account.id, search, ...period }
              : null
          }
        />
      )}
      {!permissionDenied && report.isSuccess && visibleReport && hasData && (
        <LecturerFinanceData
          key={visibleReport.lecturer.id}
          report={visibleReport}
        />
      )}
    </div>
  );
}
