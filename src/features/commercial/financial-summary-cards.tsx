/** Dashboard cards for the original-currency summary authorized by the server. */
import { type ReactNode } from "react";
import { Link } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { ArrowUpRight } from "lucide-react";
import { useAuth } from "../auth/auth-context";
import { money } from "../../lib/dates";
import { ErrorState, Loading } from "../../components/common";
import { dashboardFinancialSummaryQuery } from "./financial-summary-api";
import "./platform-i18n";
import "./platform.css";

const destinations = {
  platform: "/admin/finance",
  client: "/client/finance",
  lecturer: "/finance",
};

/** Link each currency total to its existing detailed workflow. */
export function FinancialSummaryCards({
  paidThisMonth,
}: { paidThisMonth?: ReactNode } = {}) {
  const { t, i18n } = useTranslation("platform");
  const { session } = useAuth();
  const summary = useQuery(dashboardFinancialSummaryQuery(session!.user.id));
  if (summary.isSuccess && !summary.data.length && !paidThisMonth) return null;
  const percent = new Intl.NumberFormat(i18n.language, {
    style: "percent",
    maximumFractionDigits: 1,
  });
  return (
    <section
      className="panel dashboard-financial"
      aria-label={t("dashboardFinance")}
    >
      <h2>{t("dashboardFinance")}</h2>
      {paidThisMonth}
      {summary.isPending && <Loading />}
      {summary.isError && <ErrorState retry={() => void summary.refetch()} />}
      {summary.isSuccess &&
        summary.data.map((row) => {
          const label =
            row.kind === "platform"
              ? t("acceptedPlatform")
              : row.kind === "client"
                ? row.organisation_name
                : t("ownCompensation");
          // A share is comparable only within the same currency and with a positive known total.
          const fraction =
            row.kind === "platform" &&
            row.accepted_gross > 0 &&
            row.amount >= 0 &&
            row.amount <= row.accepted_gross
              ? row.amount / row.accepted_gross
              : null;
          return (
            <Link
              className="platform-summary"
              to={destinations[row.kind]}
              key={
                row.kind === "client"
                  ? `${row.organisation_id}-${row.currency}`
                  : `${row.kind}-${row.currency}`
              }
            >
              <dl>
                <div>
                  <dt>
                    {label} · {row.currency}
                  </dt>
                  <dd>{money(row.amount, row.currency, i18n.language)}</dd>
                </div>
                {row.kind === "platform" && (
                  <div>
                    <dt>{t("acceptedGross")}</dt>
                    <dd>
                      {money(row.accepted_gross, row.currency, i18n.language)}
                    </dd>
                  </div>
                )}
              </dl>
              {row.kind === "client" && <small>{t("confirmedSpend")}</small>}
              {fraction !== null && (
                <div className="platform-summary-share">
                  <span>
                    {t("dashboardShare", { percent: percent.format(fraction) })}
                  </span>
                  <meter min={0} max={1} value={fraction} aria-hidden="true" />
                </div>
              )}
              <ArrowUpRight
                className="platform-summary-arrow"
                size={18}
                aria-hidden="true"
              />
            </Link>
          );
        })}
    </section>
  );
}
