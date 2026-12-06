/** Management overview for course readiness, operational exceptions and authorised financial scenarios. */
import {
  ArrowDownRight,
  ClipboardList,
  FileWarning,
  History,
  UsersRound,
} from "lucide-react";
import { DateTime } from "luxon";
import { lazy, Suspense, type ReactNode, useState } from "react";
import { Link } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { useAuth } from "../auth/auth-context";
import { permissionsQuery } from "../../lib/queries";
import { dateTime, formatUtcDate, money } from "../../lib/dates";
import { useLoadOnIntersection } from "../../lib/use-load-on-intersection";
import { Button } from "../../components/ui/button";
import { ResultFilter } from "../../components/result-filter";
import {
  ErrorState,
  Field,
  Loading,
  Notice,
  PageHeading,
} from "../../components/common";
import {
  controlCenterQuery,
  forecastQuery,
  type ControlCenter,
} from "./finance-api";
import { FinancePeriodFilter } from "./finance-period";
import { ForecastExport } from "./forecast-export";
import { sessionCacheBoundary } from "../auth/session-cache-boundary";
import { CourseStartPanel } from "../readiness/course-start";
import "./finance-i18n";
import "./finance.css";
import "./control-center.css";

const TrainingControl = lazy(() => import("./training-control"));

/** Keep each bounded list available as an individually named, linkable region. */
function Section({
  id,
  title,
  count,
  children,
}: {
  id: string;
  title: string;
  count: number;
  children: ReactNode;
}) {
  const { t } = useTranslation("financeOps");
  return (
    <section
      id={id}
      className="panel control-section"
      aria-label={title}
      tabIndex={-1}
    >
      <div className="control-section-heading">
        <h2>{title}</h2>
        <span className="control-count" aria-label={t("visible", { count })}>
          {count}
        </span>
      </div>
      {count ? children : <p className="control-empty">{t("noItems")}</p>}
    </section>
  );
}

const REQUEST_BATCH_SIZE = 8;

/** Reset the searchable queue when the actor or applied period changes. */
function CompanyRequestQueue({
  requests,
  timeZone,
  canManageRequests,
}: {
  requests: ControlCenter["requests"];
  timeZone: string;
  canManageRequests: boolean;
}) {
  const { t, i18n } = useTranslation("financeOps");
  const [search, setSearch] = useState("");
  const [visibleCount, setVisibleCount] = useState(REQUEST_BATCH_SIZE);
  const term = search.trim().toLocaleLowerCase(i18n.language);
  const matches = term
    ? requests.filter((request) =>
        [request.title, request.organisation_name].some((value) =>
          value.toLocaleLowerCase(i18n.language).includes(term),
        ),
      )
    : requests;
  const hasMore = visibleCount < matches.length;
  const showMore = () =>
    setVisibleCount((current) =>
      Math.min(current + REQUEST_BATCH_SIZE, matches.length),
    );
  const footer = useLoadOnIntersection<HTMLDivElement>({
    enabled: hasMore,
    onIntersect: showMore,
    pageKey: `${term}:${visibleCount}`,
    rootMargin: "0px",
  });

  return (
    <section
      id="control-requests"
      className="panel control-requests control-section"
      aria-label={t("requests")}
      tabIndex={-1}
    >
      <div className="control-section-heading">
        <h2>{t("requests")}</h2>
        <span className="control-count" aria-hidden="true">
          {requests.length}
        </span>
      </div>
      {(requests.length > REQUEST_BATCH_SIZE || search) && (
        <Field id="control-request-search" label={t("searchRequests")}>
          <input
            type="search"
            value={search}
            onChange={(event) => {
              setSearch(event.target.value);
              setVisibleCount(REQUEST_BATCH_SIZE);
            }}
          />
        </Field>
      )}
      <p className="muted" role="status">
        {t("visibleRequests", {
          count: Math.min(visibleCount, matches.length),
          total: matches.length,
        })}
      </p>
      {!matches.length ? (
        <p className="control-empty">
          {term && requests.length ? t("noMatchingRequests") : t("noItems")}
        </p>
      ) : (
        <>
          <div
            className="control-request-scroll"
            role="group"
            aria-label={t("requests")}
            tabIndex={0}
          >
            <ul role="list">
              {matches.slice(0, visibleCount).map((item) => (
                <li key={item.id}>
                  <div>
                    <strong>{item.title}</strong>
                    <span className="muted">
                      {item.organisation_name} ·{" "}
                      <time dateTime={item.created_at}>
                        {dateTime(item.created_at, i18n.language, timeZone)}
                      </time>
                    </span>
                  </div>
                  {item.job_id ? (
                    <Link to={`/jobs/${item.job_id}`}>{t("openJob")}</Link>
                  ) : canManageRequests ? (
                    <Link
                      to={`/client?company=${item.organisation_id}&request=${item.id}`}
                    >
                      {t("manageRequests")}
                    </Link>
                  ) : null}
                </li>
              ))}
            </ul>
            {hasMore && (
              <div
                className="control-request-sentinel"
                ref={footer}
                aria-hidden="true"
              />
            )}
          </div>
          {hasMore && (
            <Button
              className="control-request-more"
              type="button"
              variant="secondary"
              onClick={showMore}
            >
              {t("moreRequests")}
            </Button>
          )}
        </>
      )}
    </section>
  );
}

/** Source counts are the visible records in the already-authorised period response. */
function OperationalLinks({ info }: { info: ControlCenter }) {
  const { t } = useTranslation("financeOps");
  const entries = [
    {
      id: "unstaffed",
      label: t("unstaffed"),
      count: info.unstaffed.length,
      Icon: UsersRound,
    },
    {
      id: "missing-documents",
      label: t("missing_documents"),
      count: info.missing_documents.length,
      Icon: FileWarning,
    },
    {
      id: "cancellations",
      label: t("cancellations"),
      count: info.cancellations.length,
      Icon: History,
    },
    {
      id: "requests",
      label: t("requests"),
      count: info.requests.length,
      Icon: ClipboardList,
    },
  ];
  return (
    <nav className="control-overview" aria-label={t("operationalOverview")}>
      {entries.map(({ id, label, count, Icon }) => (
        <a
          key={id}
          href={`#control-${id}`}
          className={`control-metric control-metric--${id}`}
        >
          <Icon size={18} aria-hidden="true" />
          <strong>{count}</strong>
          <span>{label}</span>
          <ArrowDownRight
            className="control-metric-arrow"
            size={16}
            aria-hidden="true"
          />
        </a>
      ))}
    </nav>
  );
}

/** Keep the shared period, operational queries and finance scenario bound to the current actor. */
export function ControlCenterPage() {
  const { session } = useAuth();
  const actor = session!.user.id;
  const boundary = sessionCacheBoundary(session?.access_token);
  const { t, i18n } = useTranslation("financeOps");
  const [showTraining, setShowTraining] = useState(false);
  const [period, setPeriod] = useState(() => ({
      from: DateTime.now().minus({ days: 30 }).toISODate()!,
      until: DateTime.now().plus({ days: 60 }).toISODate()!,
    })),
    [draftProbability, setDraftProbability] = useState("0"),
    [probability, setProbability] = useState(0);
  const permissions = useQuery(permissionsQuery(actor));
  const permitted =
      !permissions.isError &&
      Boolean(permissions.data?.includes("jobs.manage")),
    canFinance =
      !permissions.isError &&
      Boolean(permissions.data?.includes("finance.manage"));
  const query = useQuery(controlCenterQuery(actor, period, permitted));
  const forecast = useQuery(
    forecastQuery(actor, period, probability, permitted && canFinance),
  );
  if (permissions.isPending) return <Loading />;
  if (permissions.isError)
    return <ErrorState retry={() => void permissions.refetch()} />;
  if (!permitted)
    return (
      <>
        <PageHeading title={t("controlCenter")} />
        <Notice kind="error">{t("denied")}</Notice>
      </>
    );
  const info = query.data;
  return (
    <div className="control-center">
      <PageHeading title={t("controlCenter")} description={t("controlHelp")} />
      <div className="control-toolbar result-tools">
        <p className="result-filter-context">
          {t("appliedPeriod", {
            from: formatUtcDate(period.from, i18n.language),
            until: formatUtcDate(period.until, i18n.language),
          })}
        </p>
        {info && !query.isError && (
          <div className="control-toolbar-actions">
            <Button
              variant="secondary"
              disabled={query.isFetching}
              onClick={() => void query.refetch()}
            >
              {t("refresh")}
            </Button>
            {permissions.data?.some((permission) =>
              ["audit.read", "audit.activity.read"].includes(permission),
            ) && <Link to="/admin/audit">{t("openHistory")}</Link>}
          </div>
        )}
        <ResultFilter label={t("changePeriod")}>
          <FinancePeriodFilter period={period} onChange={setPeriod} />
        </ResultFilter>
      </div>
      {info && !query.isError && <OperationalLinks info={info} />}
      {permissions.data?.includes("courses.manage") && (
        <div className="control-readiness">
          <CourseStartPanel actor={actor} />
        </div>
      )}
      {query.isPending ? (
        <Loading />
      ) : query.isError ? (
        <ErrorState retry={() => void query.refetch()} />
      ) : (
        info && (
          <>
            <div className="control-group-heading">
              <h2>{t("operationalOverview")}</h2>
              <p>
                {info.time_zone} · {t("bounded")}
              </p>
            </div>
            <div className="control-operations">
              <div className="control-exceptions">
                <Section
                  id="control-unstaffed"
                  title={t("unstaffed")}
                  count={info.unstaffed.length}
                >
                  <ul>
                    {info.unstaffed.map((item) => (
                      <li key={item.id}>
                        <Link to={`/jobs/${item.id}`}>{item.title}</Link>
                        <p>
                          {item.customer_name} ·{" "}
                          {t("positions", { count: item.open_positions })}
                        </p>
                        <small>
                          {dateTime(
                            item.starts_at,
                            i18n.language,
                            info.time_zone,
                          )}
                        </small>
                      </li>
                    ))}
                  </ul>
                </Section>
                <Section
                  id="control-missing-documents"
                  title={t("missing_documents")}
                  count={info.missing_documents.length}
                >
                  <ul>
                    {info.missing_documents.map((item) => (
                      <li key={item.id}>
                        <Link to={`/jobs/${item.id}`}>{item.title}</Link>
                      </li>
                    ))}
                  </ul>
                </Section>
                <Section
                  id="control-cancellations"
                  title={t("cancellations")}
                  count={info.cancellations.length}
                >
                  <ul>
                    {info.cancellations.map((item, index) => (
                      <li key={`${item.id}:${index}`}>
                        <Link to={`/jobs/${item.job_id}`}>{item.title}</Link>
                        <p>
                          {dateTime(
                            item.created_at,
                            i18n.language,
                            info.time_zone,
                          )}
                        </p>
                      </li>
                    ))}
                  </ul>
                </Section>
              </div>
              <CompanyRequestQueue
                key={JSON.stringify([
                  actor,
                  boundary,
                  period.from,
                  period.until,
                ])}
                requests={info.requests}
                canManageRequests={
                  permissions.data?.includes("finance.gross.read") ?? false
                }
                timeZone={info.time_zone}
              />
            </div>
            <div className="control-group-heading">
              <h2>{t("monitoring")}</h2>
            </div>
            <div className="control-monitoring">
              <Section
                id="control-contracts"
                title={t("contracts_expiring")}
                count={info.contracts_expiring.length}
              >
                <ul>
                  {info.contracts_expiring.map((item) => (
                    <li key={item.id}>
                      {permissions.data?.includes("contracts.manage") && (
                        <>
                          <Link to={`/admin/contracts?user=${item.user_id}`}>
                            {t("contracts")}
                          </Link>
                          {" · "}
                        </>
                      )}
                      <time dateTime={item.expires_at}>
                        {dateTime(
                          item.expires_at,
                          i18n.language,
                          info.time_zone,
                        )}
                      </time>
                    </li>
                  ))}
                </ul>
              </Section>
              <Section
                id="control-qualifications"
                title={t("qualifications_expiring")}
                count={info.qualifications_expiring.length}
              >
                <ul>
                  {info.qualifications_expiring.map((item) => (
                    <li key={`${item.user_id}:${item.topic_id}`}>
                      <Link to={`/people/${item.user_id}`}>
                        {i18n.language.startsWith("de")
                          ? item.label_de
                          : item.label_en}
                      </Link>
                      <p>
                        {dateTime(
                          item.valid_until,
                          i18n.language,
                          info.time_zone,
                        )}
                      </p>
                    </li>
                  ))}
                </ul>
              </Section>
              <Section
                id="control-preparation"
                title={t("preparation")}
                count={info.preparation.length}
              >
                <ul>
                  {info.preparation.map((item) => (
                    <li key={item.run_id}>
                      <Link to={`/courses/${item.run_id}/workspace`}>
                        {t("openCourse")}
                      </Link>
                      <p>
                        {t("progress", {
                          done: item.complete,
                          total: item.total,
                        })}
                      </p>
                      <progress
                        value={item.complete}
                        max={item.total || 1}
                        aria-label={t("progress", {
                          done: item.complete,
                          total: item.total,
                        })}
                      />
                    </li>
                  ))}
                </ul>
              </Section>
              <Section
                id="control-quality"
                title={t("quality")}
                count={info.quality.length}
              >
                <ul>
                  {info.quality.map((item) => (
                    <li key={item.run_id}>
                      <Link to={`/courses/${item.run_id}/workspace`}>
                        {t("openCourse")}
                      </Link>
                      <p>{t("responses", { count: item.responses })}</p>
                      <p>
                        {item.average_rating === null
                          ? t("suppressed")
                          : t("rating", {
                              value: new Intl.NumberFormat(i18n.language, {
                                maximumFractionDigits: 2,
                              }).format(item.average_rating),
                            })}
                      </p>
                    </li>
                  ))}
                </ul>
              </Section>
            </div>
          </>
        )
      )}
      {(permissions.data?.includes("courses.manage") ||
        permissions.data?.includes("finance.gross.read")) && (
        <details
          className="panel training-control"
          onToggle={(event) => setShowTraining(event.currentTarget.open)}
        >
          <summary>{t("trainingOverview")}</summary>
          {showTraining && (
            <Suspense fallback={<Loading />}>
              <TrainingControl key={boundary} actor={actor} period={period} />
            </Suspense>
          )}
        </details>
      )}
      {canFinance && (
        <section className="panel control-forecast" aria-label={t("forecast")}>
          <h2>{t("forecast")}</h2>
          <p>{t("forecastHelp")}</p>
          <details className="control-scenario-settings">
            <summary>{t("scenarioSettings")}</summary>
            <form
              className="finance-scenario"
              onSubmit={(event) => {
                event.preventDefault();
                const value = Number(draftProbability);
                if (Number.isFinite(value) && value >= 0 && value <= 100)
                  setProbability(value / 100);
              }}
            >
              <Field id="pipeline-probability" label={t("probability")}>
                <input
                  id="pipeline-probability"
                  type="number"
                  required
                  min="0"
                  max="100"
                  step="1"
                  value={draftProbability}
                  onChange={(event) => setDraftProbability(event.target.value)}
                />
              </Field>
              <Button type="submit">{t("calculate")}</Button>
            </form>
          </details>
          {forecast.isPending ? (
            <Loading />
          ) : forecast.isError ? (
            <ErrorState retry={() => void forecast.refetch()} />
          ) : (
            <>
              <p>{t("paymentsHelp")}</p>
              <ForecastExport
                key={JSON.stringify([
                  actor,
                  boundary,
                  period.from,
                  period.until,
                  probability,
                ])}
                actor={actor}
                boundary={boundary}
                period={period}
                probability={probability}
                hasRows={forecast.data.months.length > 0}
              />
              {/* The wide table must remain keyboard-scrollable on mobile.
                  A named group avoids duplicating the surrounding region. */}
              <div
                className="finance-table-scroll"
                role="group"
                aria-label={t("forecast")}
                tabIndex={0}
              >
                <table className="finance-table">
                  <caption>
                    {t("forecast")} ·{" "}
                    {new Intl.NumberFormat(i18n.language, {
                      style: "percent",
                    }).format(forecast.data.pipeline_probability)}
                  </caption>
                  <thead>
                    <tr>
                      <th scope="col">{t("month")}</th>
                      <th scope="col">{t("currency")}</th>
                      <th scope="col">{t("acceptedCost")}</th>
                      {forecast.data.gross_authorized && (
                        <>
                          <th scope="col">{t("knownGross")}</th>
                          <th scope="col">{t("knownMargin")}</th>
                        </>
                      )}
                      <th scope="col">{t("pipelineCost")}</th>
                      {forecast.data.gross_authorized && (
                        <th scope="col">{t("pipelineGross")}</th>
                      )}
                      <th scope="col">{t("payments")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {forecast.data.months.map((item) => (
                      <tr key={`${item.month}:${item.currency}`}>
                        <th scope="row">{item.month}</th>
                        <td>{item.currency}</td>
                        <td>
                          {money(
                            item.accepted_lecturer_cost,
                            item.currency,
                            i18n.language,
                          )}
                        </td>
                        {forecast.data.gross_authorized && (
                          <>
                            <td>
                              {item.accepted_gross_known === null
                                ? t("unknown")
                                : money(
                                    item.accepted_gross_known,
                                    item.currency,
                                    i18n.language,
                                  )}
                              {Boolean(item.unknown_gross_claims) && (
                                <p>
                                  {t("unknownGross", {
                                    count: item.unknown_gross_claims!,
                                  })}
                                </p>
                              )}
                            </td>
                            <td>
                              {item.accepted_margin_known === null
                                ? t("unknown")
                                : money(
                                    item.accepted_margin_known,
                                    item.currency,
                                    i18n.language,
                                  )}
                            </td>
                          </>
                        )}
                        <td>
                          {item.pipeline_lecturer_cost_known === null
                            ? t("unknown")
                            : money(
                                item.pipeline_lecturer_cost_known,
                                item.currency,
                                i18n.language,
                              )}
                          {item.pipeline_cost_unknown_positions > 0 && (
                            <p>
                              {t("unknownPipelineCost", {
                                count: item.pipeline_cost_unknown_positions,
                              })}
                            </p>
                          )}
                        </td>
                        {forecast.data.gross_authorized && (
                          <td>
                            {item.pipeline_gross_known === null
                              ? t("unknown")
                              : money(
                                  item.pipeline_gross_known,
                                  item.currency,
                                  i18n.language,
                                )}
                          </td>
                        )}
                        <td>
                          {money(
                            item.lecturer_invoice_payments,
                            item.currency,
                            i18n.language,
                          )}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
              {!forecast.data.months.length && <p>{t("noItems")}</p>}
            </>
          )}
        </section>
      )}
    </div>
  );
}
