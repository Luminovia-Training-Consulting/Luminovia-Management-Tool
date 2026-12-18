/** Company-only accepted gross fee history, grouped by the server's company-local months. */
import { useId, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link, useSearchParams, type To } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { DateTime } from "luxon";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { downloadCsv } from "../../lib/csv";
import { money } from "../../lib/dates";
import { requireOnline, useOnline } from "../../lib/online";
import { db } from "../../lib/supabase";
import { accountMemberships } from "../accounts/api";
import { sessionCacheBoundary } from "../auth/session-cache-boundary";
import {
  clientOrganisationsQuery,
  companyMonthlySpendingQuery,
  type CompanyMonthlySpending,
  readCompanyMonthlySpending,
} from "./commission-api";
import "./commercial.css";
import "./platform-i18n";

type SpendingScope = {
  actor: string;
  organisation: string | null;
  boundary: string | null;
};

/** Download only a freshly authorised company projection for the displayed twelve-month window. */
export function CompanySpendingDownload({
  actor,
  organisation,
  boundary,
}: SpendingScope) {
  const { t } = useTranslation("platform");
  const online = useOnline();
  const request = useRef<AbortController | null>(null);
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<"empty" | "error" | null>(null);

  // The caller keys this action by account, session and selected company.
  // Cancel the scoped read when that action leaves the page or is replaced.
  useLayoutEffect(
    () => () => {
      request.current?.abort();
      request.current = null;
    },
    [],
  );

  async function exportSpending() {
    if (request.current) return;
    const controller = new AbortController();
    request.current = controller;
    const isCurrent = () => request.current === controller;
    setBusy(true);
    setResult(null);
    try {
      requireOnline();
      const rows = await readCompanyMonthlySpending(
        organisation,
        controller.signal,
      );
      if (!isCurrent()) return;
      const { data, error } = await db().auth.getSession();
      if (!isCurrent()) return;
      requireOnline();
      if (error) throw error;
      if (
        data.session?.user.id !== actor ||
        sessionCacheBoundary(data.session?.access_token) !== boundary
      )
        return;

      if (!rows.length) {
        setResult("empty");
        return;
      }
      downloadCsv("company-accepted-fees.csv", [
        [
          t("companySpendingExportOrganisation"),
          t("companySpendingExportMonth"),
          t("companySpendingExportCurrency"),
          t("confirmedSpend"),
        ],
        ...rows.map((row) => [
          row.organisation_name,
          row.month_start.slice(0, 7),
          row.currency,
          row.gross_amount,
        ]),
      ]);
    } catch {
      if (isCurrent()) setResult("error");
    } finally {
      if (isCurrent()) {
        request.current = null;
        setBusy(false);
      }
    }
  }

  return (
    <div>
      <Button
        variant="secondary"
        disabled={!online || busy}
        onClick={() => void exportSpending()}
      >
        {t(busy ? "companySpendingExportBusy" : "companySpendingExport")}
      </Button>
      {result === "empty" && <Notice>{t("noAcceptedSpending")}</Notice>}
      {result === "error" && (
        <Notice kind="error">{t("companySpendingExportFailed")}</Notice>
      )}
    </div>
  );
}

export function CompanySpendingChart({
  rows,
  exportLink,
}: {
  rows: CompanyMonthlySpending[];
  exportLink: To;
}) {
  const { t, i18n } = useTranslation("platform");
  const groups = useMemo(() => {
    const indexed = new Map<
      string,
      {
        first: CompanyMonthlySpending;
        byMonth: Map<string, CompanyMonthlySpending>;
      }
    >();
    for (const row of rows) {
      const key = `${row.organisation_id}:${row.currency}`;
      const group = indexed.get(key) ?? { first: row, byMonth: new Map() };
      group.byMonth.set(row.month_start.slice(0, 7), row);
      indexed.set(key, group);
    }
    return indexed;
  }, [rows]);
  const now = DateTime.now();
  return (
    <section
      className="panel finance-trends"
      aria-labelledby="company-spending-title"
    >
      <div className="commercial-section-heading">
        <div>
          <h2 id="company-spending-title">{t("monthlyAcceptedSpending")}</h2>
          <p className="muted commercial-small">
            {t("monthlyAcceptedSpendingHint")}
          </p>
        </div>
        <Button asChild variant="secondary">
          <Link to={exportLink}>
            {t("financeExports", { ns: "translation" })}
          </Link>
        </Button>
      </div>
      {!groups.size && <p>{t("noAcceptedSpending")}</p>}
      <div className="finance-trend-currencies">
        {[...groups].map(([key, { first, byMonth }]) => {
          const current = now.setZone(first.time_zone).startOf("month");
          const points = Array.from({ length: 12 }, (_, index) => {
            const month = current.minus({ months: 11 - index });
            return { month, entry: byMonth.get(month.toFormat("yyyy-MM")) };
          });
          const maximum = Math.max(
            0.01,
            ...points.map(({ entry }) => Number(entry?.gross_amount ?? 0)),
          );
          return (
            <section className="finance-trend-currency" key={key}>
              <h3>
                {first.organisation_name} · {first.currency}
              </h3>
              <p className="muted commercial-small">{first.time_zone}</p>
              <ol
                aria-label={`${t("monthlyAcceptedSpending")}: ${first.organisation_name} ${first.currency}`}
              >
                {points.map(({ month, entry }) => {
                  const label = month
                    .setLocale(i18n.language)
                    .toLocaleString({ month: "short", year: "numeric" });
                  const amount = Number(entry?.gross_amount ?? 0);
                  const formatted = money(
                    amount,
                    first.currency,
                    i18n.language,
                  );
                  return (
                    <li
                      className="finance-trend-row"
                      key={month.toFormat("yyyy-MM")}
                    >
                      <time dateTime={month.toISODate() ?? ""}>{label}</time>
                      <progress
                        aria-label={`${first.organisation_name} ${label}: ${formatted}`}
                        max={maximum}
                        value={amount}
                      />
                      <strong>{formatted}</strong>
                      <small className="muted">
                        {t("acceptedAssignmentsCount", {
                          count: Number(entry?.claim_count ?? 0),
                        })}
                      </small>
                    </li>
                  );
                })}
              </ol>
            </section>
          );
        })}
      </div>
    </section>
  );
}

/** Load the bounded monthly spending report directly within company finance. */
export function CompanySpendingOverview({ actor }: { actor: string }) {
  const online = useOnline();
  const monthly = useQuery({
    ...companyMonthlySpendingQuery(actor, null),
    enabled: online,
  });
  if (!online) return null;
  if (monthly.isPending) return <Loading />;
  if (monthly.isError)
    return <ErrorState retry={() => void monthly.refetch()} />;
  return (
    <CompanySpendingChart
      rows={monthly.data}
      exportLink="/client/finance/exports#company-spending"
    />
  );
}

/** Reuse the same restricted monthly report from the company exports route. */
export function CompanySpendingExports({
  actor,
  boundary,
}: Omit<SpendingScope, "organisation">) {
  const { t } = useTranslation("platform");
  const { t: accounting } = useTranslation("accounting");
  const online = useOnline();
  const selection = useId();
  const [params, setParams] = useSearchParams();
  const requested = params.get("company");
  const memberships = useQuery({
    queryKey: ["company-spending-memberships", actor, boundary],
    queryFn: () => accountMemberships(actor),
    enabled: online,
  });
  // An additional platform finance role broadens the directory RPC, so ask for
  // and display only the company IDs from this actor's current memberships.
  const membershipIds =
    memberships.data?.map(({ organisation_id }) => organisation_id) ?? [];
  const hasMemberships = memberships.isSuccess && membershipIds.length > 0;
  const options = useQuery({
    ...clientOrganisationsQuery(actor, membershipIds),
    enabled: online && hasMemberships,
  });
  const companies =
    options.data?.filter(({ id }) => membershipIds.includes(id)) ?? [];
  const organisation = companies.find(({ id }) => id === requested);
  if (!online) return null;
  if (memberships.isPending) return <Loading />;
  if (memberships.isError)
    return <ErrorState retry={() => void memberships.refetch()} />;
  if (!hasMemberships) return null;
  return (
    <section id="company-spending" className="panel accounting-export-section">
      <h2>{t("monthlyAcceptedSpending")}</h2>
      <p className="muted">{t("monthlyAcceptedSpendingHint")}</p>
      {options.isError ? (
        <ErrorState retry={() => void options.refetch()} />
      ) : options.isPending ? (
        <Loading />
      ) : (
        <>
          {(companies.length > 1 || (requested && !organisation)) && (
            <Field id={selection} label={accounting("spendingCompany")}>
              <select
                value={organisation?.id ?? ""}
                onChange={(event) => {
                  const company = event.currentTarget.value;
                  setParams(
                    (previous) => {
                      const next = new URLSearchParams(previous);
                      if (company) next.set("company", company);
                      else next.delete("company");
                      return next;
                    },
                    { replace: true },
                  );
                }}
              >
                <option value="">{accounting("allSpendingCompanies")}</option>
                {companies.map(({ id, name }) => (
                  <option key={id} value={id}>
                    {name}
                  </option>
                ))}
              </select>
            </Field>
          )}
          {requested && !organisation ? (
            <Notice kind="error">
              {accounting("spendingCompanyUnavailable")}
            </Notice>
          ) : companies.length > 0 ? (
            <CompanySpendingDownload
              key={JSON.stringify([actor, boundary, organisation?.id])}
              actor={actor}
              boundary={boundary}
              organisation={organisation?.id ?? null}
            />
          ) : (
            <p>{t("noAcceptedSpending")}</p>
          )}
        </>
      )}
    </section>
  );
}
