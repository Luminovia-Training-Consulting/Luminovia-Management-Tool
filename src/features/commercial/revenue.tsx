/**
 * Capability-gated revenue grouped by currency. Keep offers, accepted revenue and historically
 * unknown gross values visibly distinct.
 */
import { FinanceRows } from "./finance-rows";
import { currencyCodes } from "../../lib/currencies.ts";
import { useDeferredValue, useMemo, useState } from "react";
import { Link } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Download } from "lucide-react";
import { useFinanceReportExport } from "../analytics/use-finance-report-export";
import { useAuth } from "../auth/auth-context";
import { sessionCacheBoundary } from "../auth/session-cache-boundary";
import { money } from "../../lib/dates";
import { useOnline } from "../../lib/online";
import { Button } from "../../components/ui/button";
import { ResultFilter } from "../../components/result-filter";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { downloadCsv } from "./api";
import {
  commissionAccessQuery,
  commissionReportQuery,
  readCommissionReport,
  revenueTotals,
  type CommissionRecord,
} from "./commission-api";
import "./platform-i18n";
import "./platform.css";

/** Load the detailed report only after the user opens it in the finance overview. */
export function RevenuePanel() {
  const { t } = useTranslation("platform");
  const { session } = useAuth();
  const actor = session!.user.id;
  const boundary = sessionCacheBoundary(session?.access_token);
  const access = useQuery(commissionAccessQuery(actor));
  const [open, setOpen] = useState(false);
  if (!access.isSuccess || !access.data.can_manage_gross) return null;
  return (
    <details
      className="panel platform-revenue-disclosure"
      open={open}
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary>{t("revenue")}</summary>
      {open && <RevenueReport actor={actor} boundary={boundary} />}
    </details>
  );
}

type RevenueScope = "all" | "confirmed" | "unassigned";

/** Cache only rows actually searched. A locale change creates a fresh index. */
function revenueSearchIndex(language: string) {
  const index = new WeakMap<CommissionRecord, string>();
  return (row: CommissionRecord) => {
    let normalized = index.get(row);
    if (normalized === undefined) {
      normalized =
        `${row.title} ${row.organisation_name} ${row.lecturer_name ?? ""}`.toLocaleLowerCase(
          language,
        );
      index.set(row, normalized);
    }
    return normalized;
  };
}

/** Apply identical filters to the rendered report and the freshly authorized export. */
function filterRevenue(
  rows: CommissionRecord[],
  search: string,
  currency: string,
  language: string,
  scope: RevenueScope,
  index = revenueSearchIndex(language),
) {
  const needle = search.trim().toLocaleLowerCase(language);
  if (!needle && !currency && scope === "all") return rows;
  return rows.filter((row) => {
    if (currency && row.currency !== currency) return false;
    if (scope !== "all" && Boolean(row.claim_id) !== (scope === "confirmed"))
      return false;
    if (!needle) return true;
    return index(row).includes(needle);
  });
}

/** Recheck current gross access for every download, in the session that requested it. */
function RevenueCsvExport({
  actor,
  boundary,
  search,
  currency,
  scope,
  disabled,
}: {
  actor: string;
  boundary: string | null;
  search: string;
  currency: string;
  scope: RevenueScope;
  disabled: boolean;
}) {
  const { t, i18n } = useTranslation("platform");
  const common = useTranslation().t;
  const online = useOnline();
  const [delivery, setDelivery] = useState<"empty" | "error" | null>(null);
  const download = useFinanceReportExport(actor, boundary, (access) =>
    readCommissionReport(null, access),
  );

  function exportRows() {
    setDelivery(null);
    download.start("csv", (fresh) => {
      const rows = filterRevenue(fresh, search, currency, i18n.language, scope);
      if (!rows.length) {
        setDelivery("empty");
        return;
      }
      try {
        downloadCsv("luminovia-platform-revenue.csv", [
          [
            common("title"),
            t("organisations"),
            t("grossTotal"),
            t("lecturerShare"),
            t("platformShare"),
            "ISO 4217",
            common("status"),
          ],
          ...rows.map((row) => [
            row.title,
            row.organisation_name,
            row.gross_total_amount,
            row.lecturer_net_total_amount,
            row.platform_total_amount,
            row.currency,
            common(row.status),
          ]),
        ]);
      } catch {
        setDelivery("error");
      }
    });
  }

  return (
    <div>
      <Button
        variant="secondary"
        disabled={disabled || !online || download.isPending}
        onClick={exportRows}
      >
        <Download size={16} aria-hidden="true" />
        {t(download.isPending ? "exportRevenuePending" : "exportRevenue")}
      </Button>
      {delivery === "empty" && (
        <Notice>{t("revenueMatches", { count: 0 })}</Notice>
      )}
      {(download.isError || delivery === "error") && (
        <Notice kind="error">{t("exportRevenueFailed")}</Notice>
      )}
    </div>
  );
}

/** Show authorised revenue and preserve visibly unknown historical gross amounts. */
function RevenueReport({
  actor,
  boundary,
}: {
  actor: string;
  boundary: string | null;
}) {
  const { t, i18n } = useTranslation("platform");
  const common = useTranslation().t;
  const report = useQuery(commissionReportQuery(actor));
  const [search, setSearch] = useState("");
  const [currency, setCurrency] = useState("");
  const language = i18n.language;
  const [scope, setScope] = useState<RevenueScope>("all");
  const deferredSearch = useDeferredValue(search);
  const index = useMemo(() => revenueSearchIndex(language), [language]);
  const rows = useMemo(
    () =>
      filterRevenue(
        report.data ?? [],
        deferredSearch,
        currency,
        language,
        scope,
        index,
      ),
    [report.data, currency, deferredSearch, language, scope, index],
  );
  const totals = useMemo(() => revenueTotals(rows), [rows]);
  const hasAccepted = totals.some((group) => group.count > 0);
  if (report.isPending) return <Loading />;
  if (report.isError) return <ErrorState retry={() => void report.refetch()} />;
  const activeFilters =
    Number(Boolean(search.trim())) +
    Number(Boolean(currency)) +
    Number(scope !== "all");
  return (
    <section className="platform-revenue">
      <div className="commercial-section-heading">
        <div>
          <p className="muted commercial-small">{t("revenueHint")}</p>
          {hasAccepted && (
            <p className="muted commercial-small">{t("acceptedImmutable")}</p>
          )}
        </div>
        <RevenueCsvExport
          key={JSON.stringify([
            actor,
            boundary,
            search,
            currency,
            language,
            scope,
          ])}
          actor={actor}
          boundary={boundary}
          search={deferredSearch}
          scope={scope}
          currency={currency}
          disabled={!rows.length || search !== deferredSearch}
        />
      </div>
      <div className="result-tools">
        <p className="result-filter-context">
          {t("revenueMatches", { count: rows.length })}
          {currency && ` · ${currency}`}
        </p>
        <ResultFilter label={t("revenueFilters")} activeCount={activeFilters}>
          <div className="platform-filters">
            <Field id="revenue-search" label={t("revenueSearch")}>
              <input
                id="revenue-search"
                type="search"
                value={search}
                onChange={(event) => setSearch(event.target.value)}
              />
            </Field>
            <Field id="revenue-scope" label={t("revenueScope")}>
              <select
                id="revenue-scope"
                value={scope}
                onChange={(event) =>
                  setScope(event.target.value as RevenueScope)
                }
              >
                <option value="all">{t("allRevenue")}</option>
                <option value="confirmed">{t("confirmedRevenue")}</option>
                <option value="unassigned">{t("unassignedRevenue")}</option>
              </select>
            </Field>
            <Field id="revenue-currency" label={common("currency")}>
              <select
                id="revenue-currency"
                value={currency}
                onChange={(event) => setCurrency(event.target.value)}
              >
                <option value="">{t("allCurrencies")}</option>
                {currencyCodes.map((code) => (
                  <option key={code} value={code}>
                    {code}
                  </option>
                ))}
              </select>
            </Field>
            {activeFilters > 0 && (
              <Button
                type="button"
                variant="ghost"
                onClick={() => {
                  setSearch("");
                  setCurrency("");
                  setScope("all");
                }}
              >
                {t("resetRevenueFilters")}
              </Button>
            )}
          </div>
        </ResultFilter>
      </div>
      {totals.length ? (
        <div className="platform-spend-grid">
          {totals.map((group) => (
            <section className="panel platform-spend-card" key={group.currency}>
              <span className="eyebrow">{group.currency}</span>
              <span className="platform-accepted-count">
                {t("confirmedClaims", { count: group.count })}
              </span>
              <dl className="platform-revenue-totals">
                {(
                  [
                    ["platform", "confirmedMargin"],
                    ["accepted", "acceptedGross"],
                    ["lecturer", "acceptedNet"],
                    ["offered", "offeredGross"],
                  ] as const
                ).map(([key, label]) => (
                  <div key={key}>
                    <dt>{t(label)}</dt>
                    <dd>
                      {(key === "platform" || key === "accepted") &&
                      group.unknown > 0 &&
                      group.unknown === group.count
                        ? "—"
                        : money(group[key], group.currency, i18n.language)}
                    </dd>
                  </div>
                ))}
              </dl>
              <p className="muted commercial-small">{t("marginBasis")}</p>
              {group.unknown > 0 && (
                <p className="muted commercial-small">
                  {t("unknownGross", { count: group.unknown })}
                </p>
              )}
            </section>
          ))}
        </div>
      ) : (
        <p className="panel commercial-empty">{t("revenueEmpty")}</p>
      )}
      {rows.length > 0 && (
        <FinanceRows
          key={JSON.stringify([deferredSearch, currency, scope])}
          label={t("revenue")}
          total={rows.length}
          panel
        >
          {(shown) => (
            <table className="commercial-table">
              <thead>
                <tr>
                  <th>{common("title")}</th>
                  <th>{t("organisations")}</th>
                  <th>{t("grossTotal")}</th>
                  <th>{t("lecturerShare")}</th>
                  <th>{t("platformShare")}</th>
                  <th>{common("status")}</th>
                </tr>
              </thead>
              <tbody>
                {rows.slice(0, shown).map((row) => (
                  <tr key={`${row.job_id}:${row.claim_id ?? "unclaimed"}`}>
                    <td>
                      <Link to={`/jobs/${row.job_id}`}>{row.title}</Link>
                      <small>{row.lecturer_name}</small>
                    </td>
                    <td>{row.organisation_name}</td>
                    <td>
                      {row.gross_total_amount === null
                        ? "—"
                        : money(
                            Number(row.gross_total_amount),
                            row.currency,
                            i18n.language,
                          )}
                    </td>
                    <td>
                      {money(
                        Number(row.lecturer_net_total_amount),
                        row.currency,
                        i18n.language,
                      )}
                    </td>
                    <td>
                      {row.platform_total_amount === null
                        ? "—"
                        : money(
                            Number(row.platform_total_amount),
                            row.currency,
                            i18n.language,
                          )}
                      <small>
                        {row.platform_percent === null
                          ? t("legacyPricing")
                          : `${Number(row.platform_percent).toLocaleString(i18n.language)} %`}
                      </small>
                    </td>
                    <td>{common(row.status)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </FinanceRows>
      )}
    </section>
  );
}
