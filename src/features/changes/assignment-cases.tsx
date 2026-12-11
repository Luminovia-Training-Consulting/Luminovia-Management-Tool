/** Request-desk entry points and history for withdrawal, sickness and teaching cover. */
import { useId, useState } from "react";
import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { ErrorState, Field, Loading, TextLink } from "../../components/common";
import { Button } from "../../components/ui/button";
import { dateTime } from "../../lib/dates";
import { canRetryNextPage } from "../../lib/paged-read";
import { ownJobClaimQuery, profileQuery } from "../../lib/queries";
import { JobSickDay } from "../jobs/sick-day";
import { JobWithdrawalPanel } from "../jobs/withdrawal";
import "../jobs/withdrawal-i18n";
import "../jobs/lifecycle.css";
import {
  assignmentCaseHistoryQuery,
  upcomingAssignmentCasesQuery,
  withdrawalCasesQuery,
} from "./case-queries";
import type { AssignmentChangeCasePage, ChangeCandidate } from "./schema";

type CaseAction = "withdraw" | "sick" | "cover";

/** Resolve the exact server-backed session IDs only after selecting the assignment. */
function SickDayAction({
  actor,
  job,
  zone,
}: {
  actor: string;
  job: string;
  zone: string;
}) {
  const { t } = useTranslation("changes");
  const claim = useQuery(ownJobClaimQuery(actor, job));
  if (claim.isPending) return <Loading />;
  if (claim.isError) return <ErrorState retry={() => void claim.refetch()} />;
  if (!claim.data) return <p>{t("assignmentUnavailable")}</p>;
  return <JobSickDay claim={claim.data} zone={zone} />;
}

/** Scope the chooser to existing authorized inputs and send handovers to the assignment panel. */
function AssignmentCasePicker({
  actor,
  action,
  candidates,
}: {
  actor: string;
  action: CaseAction;
  candidates: ChangeCandidate[];
}) {
  const { t } = useTranslation("changes");
  const id = useId();
  const [selected, setSelected] = useState("");
  const own = useQuery({
    ...upcomingAssignmentCasesQuery(actor),
    enabled: action !== "cover",
  });
  if (action !== "cover" && own.isPending) return <Loading />;
  if (action !== "cover" && own.isError)
    return <ErrorState retry={() => void own.refetch()} />;
  const options =
    action === "cover"
      ? [
          ...new Map(
            candidates.map(({ current }) => [
              current.job_id,
              {
                id: current.job_id,
                title: current.title,
                zone: current.time_zone,
              },
            ]),
          ).values(),
        ]
      : (own.data ?? []).map(({ job_id, jobs }) => ({
          id: job_id,
          title: jobs.title,
          zone: jobs.time_zone,
        }));
  const job = options.find(({ id }) => id === selected);
  return (
    <div className="changes-case-picker">
      {options.length ? (
        <Field id={id} label={t("selectAssignment")}>
          <select
            id={id}
            value={job?.id ?? ""}
            onChange={(event) => setSelected(event.target.value)}
          >
            <option value="">{t("selectAssignment")}</option>
            {options.map((entry) => (
              <option key={entry.id} value={entry.id}>
                {entry.title}
              </option>
            ))}
          </select>
        </Field>
      ) : (
        <p>{t("noCaseAssignments")}</p>
      )}
      {job &&
        (action === "cover" ? (
          <TextLink to={`/jobs/${job.id}#job-allocation`}>
            {t("openHandover")}
          </TextLink>
        ) : action === "withdraw" ? (
          <JobWithdrawalPanel key={job.id} jobId={job.id} zone={job.zone} />
        ) : (
          <SickDayAction
            key={job.id}
            actor={actor}
            job={job.id}
            zone={job.zone}
          />
        ))}
      <TextLink to={action === "cover" ? "/courses" : "/calendar"}>
        {t(action === "cover" ? "openCourses" : "openCalendar")}
      </TextLink>
    </div>
  );
}

/** Keep role-specific actions collapsed until needed, above the active request list. */
export function AssignmentCaseActions({
  actor,
  canTeach,
  canManage,
  candidates,
  startCancellation,
  onChooseCover,
  coverLoading,
  coverFailed,
  retryCover,
}: {
  actor: string;
  canTeach: boolean;
  canManage: boolean;
  candidates: ChangeCandidate[];
  startCancellation?: () => void;
  onChooseCover: () => void;
  coverLoading: boolean;
  coverFailed: boolean;
  retryCover: () => void;
}) {
  const { t } = useTranslation("changes");
  const [action, setAction] = useState<CaseAction>();
  if (!canTeach && !canManage) return null;
  const choices: CaseAction[] = [
    ...(canTeach ? (["withdraw", "sick"] as const) : []),
    ...(canManage ? (["cover"] as const) : []),
  ];
  return (
    <>
      <div
        className="changes-controls"
        aria-label={t("caseActions")}
        role="group"
      >
        {startCancellation && (
          <Button type="button" variant="secondary" onClick={startCancellation}>
            {t("startCancellation")}
          </Button>
        )}
        {choices.map((choice) => (
          <Button
            key={choice}
            type="button"
            variant={action === choice ? "default" : "secondary"}
            aria-expanded={action === choice}
            onClick={() => {
              if (choice === "cover" && choice !== action) onChooseCover();
              setAction((previous) =>
                previous === choice ? undefined : choice,
              );
            }}
          >
            {t(`case_${choice}`)}
          </Button>
        ))}
      </div>
      {action &&
        (action === "cover" && coverFailed ? (
          <ErrorState retry={retryCover} />
        ) : action === "cover" && coverLoading ? (
          <Loading />
        ) : (
          <AssignmentCasePicker
            key={action}
            actor={actor}
            action={action}
            candidates={candidates}
          />
        ))}
    </>
  );
}

/** Surface pending requests separately from closed decisions and committed assignment events. */
export function AssignmentCaseLog({
  actor,
  history,
  changes,
}: {
  actor: string;
  history: boolean;
  changes: AssignmentChangeCasePage["items"];
}) {
  const { t, i18n } = useTranslation(["changes", "withdrawal"]);
  const [page, setPage] = useState(0);
  const withdrawals = useInfiniteQuery(withdrawalCasesQuery(actor, history));
  const events = useQuery({
    ...assignmentCaseHistoryQuery(actor, page),
    enabled: history,
  });
  const profile = useQuery(profileQuery(actor));
  const retryWithdrawalsPage = canRetryNextPage(withdrawals);
  const withdrawalUnavailable = withdrawals.isError && !retryWithdrawalsPage;
  const relevant = withdrawalUnavailable
    ? []
    : (withdrawals.data?.pages.flatMap((entry) => entry.items) ?? []);
  // An approved withdrawal or applied cancellation already has its own meaningful receipt.
  const representedCancellations = new Set([
    ...relevant
      .filter(({ status }) => status === "approved")
      .map(({ claim_id }) => claim_id),
    ...changes
      .filter(({ status, proposed }) => status === "applied" && proposed.cancel)
      .map(({ claim_id }) => claim_id),
  ]);
  const eventRows = events.isSuccess
    ? events.data.events.filter(
        ({ event_type, claim_id }) =>
          event_type !== "cancelled" || !representedCancellations.has(claim_id),
      )
    : [];
  const rows = [
    ...relevant.map((item) => ({
      id: item.id,
      job: item.job_id,
      title: item.job_title,
      detail: `${t("withdrawalType")} · ${t(`withdrawal:${item.status}`)} · ${item.lecturer_name}`,
      date: item.resolved_at ?? item.created_at,
      zone: profile.data?.time_zone ?? "Europe/Berlin",
      review: item.can_review,
    })),
    ...eventRows.map(({ id, event_type, created_at, job_claims }) => ({
      id,
      job: job_claims.job_id,
      title: job_claims.jobs.title,
      detail: t(`event_${event_type}`),
      date: created_at,
      zone: job_claims.jobs.time_zone,
      review: false,
    })),
  ].sort((a, b) => Date.parse(b.date) - Date.parse(a.date));
  return (
    <section className="panel changes-case-log">
      <h2>{t(history ? "closedCaseLog" : "withdrawalQueue")}</h2>
      {(withdrawals.isPending || (history && events.isPending)) && <Loading />}
      {withdrawalUnavailable && (
        <ErrorState retry={() => void withdrawals.refetch()} />
      )}
      {retryWithdrawalsPage && (
        <ErrorState retry={() => void withdrawals.fetchNextPage()} />
      )}
      {history && events.isError && (
        <ErrorState retry={() => void events.refetch()} />
      )}
      {withdrawals.isSuccess &&
        (!history || events.isSuccess) &&
        !rows.length && <p className="muted">{t("noCases")}</p>}
      {rows.length > 0 && (
        <ul className="changes-case-rows">
          {rows.map((entry) => (
            <li key={entry.id}>
              <Link to={`/jobs/${entry.job}`}>{entry.title}</Link>
              <span>{entry.detail}</span>
              <small>{dateTime(entry.date, i18n.language, entry.zone)}</small>
              {entry.review && (
                <TextLink to={`/jobs/${entry.job}`}>
                  {t("reviewWithdrawal")}
                </TextLink>
              )}
            </li>
          ))}
        </ul>
      )}
      {withdrawals.isSuccess && withdrawals.hasNextPage && (
        <Button
          variant="secondary"
          disabled={withdrawals.isFetching}
          onClick={() => void withdrawals.fetchNextPage()}
        >
          {t("moreWithdrawals")}
        </Button>
      )}
      {history && (page > 0 || events.data?.hasMore) && (
        <div className="changes-controls">
          {page > 0 && (
            <Button
              variant="secondary"
              onClick={() => setPage((value) => value - 1)}
            >
              {t("newerEvents")}
            </Button>
          )}
          {events.isSuccess && events.data.hasMore && (
            <Button
              variant="secondary"
              onClick={() => setPage((value) => value + 1)}
            >
              {t("olderEvents")}
            </Button>
          )}
        </div>
      )}
    </section>
  );
}
