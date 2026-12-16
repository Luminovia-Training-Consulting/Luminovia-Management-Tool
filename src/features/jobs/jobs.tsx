import { z } from "zod";
import { SessionScroll } from "../../components/session-scroll";
import { DescriptionText } from "../../components/description-text";
/**
 * Marketplace entry and exact actor-scoped job detail with immediate allocation.
 * Discovery owns bounded server paging and URL filters; only the atomic online
 * RPC confirms every session and preserves the accepted commercial snapshot.
 */
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { createPortal } from "react-dom";
import { JobPricingPanel } from "../commercial/pricing";
import { JobLifecyclePanel } from "./lifecycle";
import { JobWithdrawalPanel } from "./withdrawal";
import { JobSickDay } from "./sick-day";
import { JobBriefing } from "./briefing";
import { JobRelatedNavigation } from "./related-navigation";
import {
  lifecycleQuery,
  refreshJobState,
  type LifecycleClaim,
} from "./lifecycle-api";
import { jobDetailQuery } from "./discovery-api";
import { ResourceComments } from "../comments/comments";
import { JobBuildingBlockReference } from "../operations/building-blocks";
import "../commercial/platform-i18n";
import { JobDocuments } from "../files/files";
import { trainingBlockReviewQuery } from "../training-block-import/api";
import {
  ownJobClaimQuery,
  permissionsQuery,
  profileQuery,
  topicsQuery,
  userRolesQuery,
} from "../../lib/queries";
import {
  lazy,
  Suspense,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { DismissiblePanel } from "../../components/dismissible-panel";
import { Link, useLocation, useParams } from "react-router-dom";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  CalendarDays,
  CheckCircle2,
  ChevronDown,
  ChevronLeft,
  MapPin,
} from "lucide-react";
import { useAuth } from "../auth/auth-context";
import {
  hasCourseJsonTransferRole,
  hasTeachingRole,
} from "../auth/internal-capabilities";
import { db } from "../../lib/supabase";
import { dateTime, dateTimeRange, money } from "../../lib/dates";
import type { Job } from "../../lib/types";
import { calendarAssignmentsQuery } from "../calendar/calendar-window-api";
import {
  jobSessionWindow,
  overlapsTeachingAssignments,
} from "./assignment-conflicts";
import { requireOnline, useOnline } from "../../lib/online";
import { Button } from "../../components/ui/button";
import { ErrorState, Loading, Notice } from "../../components/common";
import { AssignmentViewExport } from "./assignment-view-export";
import { sessionCacheBoundary } from "../auth/session-cache-boundary";
import {
  lecturerFinanceNavigation,
  lecturerFinancePath,
} from "../analytics/lecturer-finance-navigation";

declare const __PORTAL_INTERNAL_EDITION__: boolean;

const ImportedBlockSummary = lazy(() =>
  import("../training-block-import/job").then((module) => ({
    default: module.TrainingBlockSummary,
  })),
);
const ImportedBlockResponse = lazy(() =>
  import("../training-block-import/job").then((module) => ({
    default: module.TrainingBlockResponse,
  })),
);
const ImportedBlockManagement = lazy(() =>
  import("../training-block-import/job").then((module) => ({
    default: module.TrainingBlockManagement,
  })),
);
const ImportedBlockDocuments = lazy(() =>
  import("../training-block-import/job").then((module) => ({
    default: module.TrainingBlockDocuments,
  })),
);

const OfferDeliverySummary = lazy(
  () => import("../training/offer-delivery-summary"),
);

const CourseJsonExport = lazy(() =>
  import("../operations/course-json-transfer").then(
    ({ CourseJsonExportTool }) => ({
      default: CourseJsonExportTool,
    }),
  ),
);

const RecordPlanningTool = lazy(() =>
  import("../json-planning/record-tool").then(({ RecordPlanningTool }) => ({
    default: RecordPlanningTool,
  })),
);
const CompanyAssignmentChanges = lazy(() =>
  import("../changes/company-assignment-change").then(
    ({ CompanyAssignmentChanges }) => ({ default: CompanyAssignmentChanges }),
  ),
);

const AssignmentAmendments = lazy(() =>
  import("../changes/changes").then(({ AssignmentAmendments }) => ({
    default: AssignmentAmendments,
  })),
);

const TrainingAssignmentCompensation = lazy(() =>
  import("../commercial/training-commercial").then((module) => ({
    default: module.TrainingAssignmentCompensation,
  })),
);

/** Restore the originating view and its filters. */
function BackLink({
  companyDispatchOnly = false,
}: { companyDispatchOnly?: boolean } = {}) {
  const { t } = useTranslation();
  const { session } = useAuth();
  const { state } = useLocation();
  const search: unknown = state?.marketplaceSearch;
  const origin = state?.orderOrigin;
  const internalOrigin =
    (origin?.pathname === "/calendar" || origin?.pathname === "/courses") &&
    typeof origin.search === "string"
      ? {
          pathname: origin.pathname,
          search: new URLSearchParams(origin.search).toString(),
        }
      : null;
  const finance =
    !companyDispatchOnly && session
      ? lecturerFinanceNavigation(
          state?.lecturerFinance,
          session.user.id,
          sessionCacheBoundary(session.access_token),
        )
      : null;
  const destination =
    internalOrigin ??
    (companyDispatchOnly
      ? "/client"
      : finance
        ? lecturerFinancePath
        : {
            pathname: "/jobs",
            search:
              typeof search === "string"
                ? new URLSearchParams(search).toString()
                : "",
          });
  return (
    <Button variant="ghost" asChild>
      <Link
        to={destination}
        state={finance ? { lecturerFinance: finance } : undefined}
      >
        <ChevronLeft size={18} />
        {t("back")}
      </Link>
    </Button>
  );
}

/** Summarize the authorised offer and its current staffing beside the detail actions. */
function JobDetailLabels({
  job,
  confirmed,
}: {
  job: Job;
  confirmed: LifecycleClaim[];
}) {
  const { t, i18n } = useTranslation();
  const lifeText = useTranslation("jobLifecycle").t;
  const lecturers = confirmed
    .map(({ lecturer_name }) => lecturer_name.trim())
    .filter(Boolean);
  const company = job.customer_name.trim();
  return (
    <div className="job-detail-labels">
      <span className={`status status-${job.status}`}>
        {job.urgent_reopened_at && job.status === "published"
          ? t("sickDay:urgent")
          : t(job.status)}
      </span>
      <span>
        {job.customer_hidden
          ? job.customer_reveal_at
            ? lifeText("customerRevealAt", {
                date: dateTime(
                  job.customer_reveal_at,
                  i18n.language,
                  job.time_zone,
                ),
              })
            : lifeText("customerHidden")
          : company
            ? lifeText("detailCompany", { name: company })
            : lifeText("noCompany")}
      </span>
      {lecturers.length > 0 && (
        <span>
          {lifeText("detailLecturers", {
            count: lecturers.length,
            names: new Intl.ListFormat(i18n.language).format(lecturers),
          })}
        </span>
      )}
    </div>
  );
}

/** Display own accepted terms and request new allocation only through the atomic claim RPC. */
export function JobDetail() {
  const { id } = useParams();
  const { state: routeState, key: navigationKey } = useLocation();
  const [exportOpened, setExportOpened] = useState(false);
  const courseRunId = z.uuid().safeParse(routeState?.courseRunId).data;
  const courseDetails = courseRunId
    ? `/courses?run=${encodeURIComponent(courseRunId)}&view=course`
    : undefined;
  const { t, i18n } = useTranslation();
  const lifeText = useTranslation("jobLifecycle").t;
  const { session } = useAuth();
  const online = useOnline();
  const client = useQueryClient();
  // Move one mounted price form between the page and the editor. Switching
  // sections must preserve typed rates, breaks and in-flight writes.
  const [priceHost] = useState(() => document.createElement("div"));
  const [priceSection, setPriceSection] = useState<HTMLDivElement | null>(null);
  const [pricingTarget, setPricingTarget] = useState<HTMLDivElement | null>(
    null,
  );
  useLayoutEffect(() => {
    const target = pricingTarget ?? priceSection;
    if (!target) return;
    target.appendChild(priceHost);
    return () => priceHost.remove();
  }, [priceHost, priceSection, pricingTarget]);
  const [editButtonTarget, setEditButtonTarget] =
    useState<HTMLDivElement | null>(null);
  const [openedOfferDiscussion, setOpenedOfferDiscussion] = useState(false);
  const [accepted, setAccepted] = useState<string | null>(null);
  // Network uncertainty preserves the same operation; only a confirmed claim
  // later receives a fresh identity for a genuine reopening.
  const key = useRef<string | null>(null);
  const permissions = useQuery(permissionsQuery(session!.user.id));
  const roles = useQuery(userRolesQuery(session!.user.id));
  const teaching = roles.isSuccess && hasTeachingRole(roles.data);
  const administrator = roles.isSuccess && roles.data.includes("admin");
  const canClaim =
    teaching ||
    (administrator &&
      permissions.isSuccess &&
      permissions.data.includes("jobs.manage"));
  if (!canClaim && accepted !== null) setAccepted(null);
  const jobs = useQuery(jobDetailQuery(session!.user.id, id ?? ""));
  const job = jobs.data;
  const canReadFullJob = jobs.isSuccess && !!job && !job.dispatch_only;
  const topics = useQuery({
    ...topicsQuery,
    enabled: canReadFullJob && !!job.job_requirements.length,
  });
  const profile = useQuery({
    ...profileQuery(session!.user.id),
    enabled: canReadFullJob,
  });
  const lifecycle = useQuery({
    ...lifecycleQuery(session!.user.id, job?.id ?? ""),
    enabled: canReadFullJob,
  });
  // Use only visible confirmed claims from a successful current projection.
  const confirmedClaims = lifecycle.isSuccess
    ? lifecycle.data.claims.filter(({ status }) => status === "confirmed")
    : [];
  const checkImportedBlock = __PORTAL_INTERNAL_EDITION__ && canReadFullJob;
  const importedBlock = useQuery({
    ...trainingBlockReviewQuery(session!.user.id, job?.id ?? ""),
    enabled: checkImportedBlock && online,
  });
  const trainingBlock =
    checkImportedBlock && importedBlock.isSuccess ? importedBlock.data : null;
  const ordinaryJob =
    !checkImportedBlock || (importedBlock.isSuccess && !trainingBlock);
  const allowsClaim =
    canClaim &&
    (ordinaryJob ||
      (trainingBlock?.eligibility === "self_claim" &&
        !trainingBlock.provisional));
  const claimDetail = useQuery({
    ...ownJobClaimQuery(session!.user.id, job?.id ?? ""),
    enabled: canReadFullJob,
  });
  const ownClaim = claimDetail.isSuccess ? claimDetail.data : null;
  const offered = useMemo(
    () => jobSessionWindow(job?.job_sessions),
    [job?.job_sessions],
  );
  // An actor-scoped calendar read needs only the visible offer window and a
  // current claim capability. Start it beside the two eligibility reads, while
  // still requiring their confirmed results before the user can claim.
  const assignments = useQuery({
    ...calendarAssignmentsQuery(
      session!.user.id,
      offered?.window ?? { from: "", to: "" },
    ),
    enabled:
      canReadFullJob &&
      online &&
      canClaim &&
      !claimDetail.data &&
      !claimDetail.isError &&
      (allowsClaim || (checkImportedBlock && importedBlock.isPending)) &&
      job.status === "published" &&
      !!offered,
  });
  // The atomic RPC still checks every interval, including concurrent claims.
  const assignmentConflict = useMemo(
    () =>
      !!offered &&
      !!job &&
      assignments.isSuccess &&
      overlapsTeachingAssignments(job.id, offered.slots, assignments.data),
    [offered, job, assignments.isSuccess, assignments.data],
  );
  const invalidSchedule = Boolean(job?.job_sessions.length && !offered);
  const canCheckOverlap =
    !invalidSchedule && (!offered || assignments.isSuccess);
  const availabilityCheckFailed =
    invalidSchedule || claimDetail.isError || assignments.isError;
  // Bind consent to the actor-authorized detail and every displayed quote field.
  // A role or offer refresh may replace the price without changing the route.
  const consent = job
    ? JSON.stringify([
        job.id,
        job.terms_version,
        job.amount,
        job.total_amount,
        job.currency,
        job.rate_unit,
        job.terms,
      ])
    : null;
  const claim = useMutation({
    mutationFn: async () => {
      requireOnline();
      if (
        !job ||
        job.status !== "published" ||
        !allowsClaim ||
        accepted !== consent ||
        assignmentConflict ||
        !claimDetail.isSuccess ||
        !!ownClaim ||
        !canCheckOverlap
      )
        throw new Error("invalid");
      // The browser submits no winner/lecturer ID. The server atomically checks
      // the current actor, eligibility, every session and accepted terms.
      const { data, error } = await db().rpc("claim_job", {
        p_job_id: job.id,
        p_idempotency_key: (key.current ??= crypto.randomUUID()),
        p_terms_version: job.terms_version,
      });
      if (error) throw error;
      return data as { status: string; claim_id?: string };
    },
    onSuccess: async (result) => {
      void refreshJobState(client);
      if (trainingBlock)
        void client.invalidateQueries({ queryKey: ["training-blocks"] });
      if (result.status !== "confirmed") return;
      // Retire the reviewed request once the receipt confirms it. Keep the
      // accept control locked until the exact offer and own allocation settle.
      key.current = null;
      setAccepted(null);
      await Promise.all([
        jobs.refetch({ cancelRefetch: false }),
        claimDetail.refetch({ cancelRefetch: false }),
      ]);
    },
  });
  if (jobs.isPending) return <Loading />;
  // A confirmed denial hides retained job data. Other failures keep the
  // normal retry path, even if an earlier read succeeded.
  const detailDenied = jobs.isError && isDatabasePermissionDenied(jobs.error);
  if (jobs.isError && !detailDenied)
    return <ErrorState retry={() => void jobs.refetch()} />;
  if (detailDenied || !job)
    return (
      <>
        <BackLink />
        <Notice kind="error">
          {t(
            claim.data?.status === "filled"
              ? "claim_filled"
              : "claim_unavailable",
          )}
        </Notice>
      </>
    );
  const companyDispatchOnly = job.dispatch_only === true;
  const isMarketplaceOffer =
    job.status === "published" &&
    !ownClaim &&
    !permissions.data?.includes("jobs.manage");
  const canManageStaffJob =
    canReadFullJob &&
    __PORTAL_INTERNAL_EDITION__ &&
    roles.isSuccess &&
    hasCourseJsonTransferRole(roles.data) &&
    permissions.isSuccess &&
    permissions.data.includes("jobs.manage");
  const canEditStaffJob = ordinaryJob && canManageStaffJob;
  const canCorrectAssignment =
    canEditStaffJob &&
    job.status === "filled" &&
    job.capacity === 1 &&
    confirmedClaims.length === 1 &&
    Boolean(confirmedClaims[0].lecturer_id) &&
    confirmedClaims[0].lecturer_id !== session!.user.id;
  // Portable export independently checks the native file and finance rules.
  // Training-block eligibility only governs normal assignment editing.
  const canExportJson =
    canManageStaffJob && permissions.data?.includes("courses.manage");
  const correctionAction = online && canCorrectAssignment && (
    <Suspense fallback={null}>
      <RecordPlanningTool
        session={session!}
        kind="job"
        id={job.id}
        label={lifeText(
          job.company_internal ? "correctSchedule" : "correctAssignment",
        )}
        showForm
      />
    </Suspense>
  );
  const personalAssignment =
    !companyDispatchOnly && teaching && ownClaim?.status === "confirmed"
      ? ownClaim
      : null;
  // An offer can be visible before the actor's confirmed allocation arrives.
  // Hold dates and agreed terms until that exact read can distinguish the two.
  const verifyingAllocation =
    !companyDispatchOnly &&
    (!roles.isSuccess || teaching || administrator || !!claimDetail.data) &&
    (job.status === "filled" ||
      job.confirmed_count > 0 ||
      !!claimDetail.data) &&
    (!claimDetail.isSuccess || (!ownClaim && claimDetail.isFetching));
  const showTermsPanel = !companyDispatchOnly && !verifyingAllocation;
  const zone =
    trainingBlock || companyDispatchOnly
      ? job.time_zone
      : (profile.data?.time_zone ?? job.time_zone);
  // An accepted claim remains the source for agreed fees and conditions
  // even if the current offer is subsequently edited.
  const terms = ownClaim ?? job;
  const description = trainingBlock?.description ?? job.description ?? "";
  const result = claim.data?.status;
  const resultKey =
    result &&
    [
      "filled",
      "conflict",
      "not_eligible",
      "prerequisite_missing",
      "terms_changed",
      "unavailable",
      "quote_unavailable",
    ].includes(result)
      ? `claim_${result}`
      : "error";
  const assignedSessions =
    ownClaim?.status === "confirmed"
      ? ownClaim.assignment_sessions.filter(({ released_at }) => !released_at)
      : undefined;
  const sessionLabel = t(
    verifyingAllocation
      ? "jobRelated:assignmentData"
      : assignedSessions
        ? "assignedSessions"
        : "sessions",
  );
  const sessions = verifyingAllocation
    ? []
    : [...(assignedSessions ?? job.job_sessions)].sort(
        (a, b) => Date.parse(a.starts_at) - Date.parse(b.starts_at),
      );
  const period =
    sessions.length > 1
      ? dateTimeRange(
          sessions[0].starts_at,
          sessions.at(-1)!.ends_at,
          i18n.language,
          job.time_zone,
        )
      : null;
  const deliveryFallback = job.delivery_summary ? (
    <>
      <span>{t(job.delivery_summary.mode)}</span>
      {job.delivery_summary.locations.map(({ city, country }) => (
        <span key={`${city}:${country}`}>
          <MapPin size={17} aria-hidden="true" />
          {[city, country].filter(Boolean).join(", ")}
        </span>
      ))}
    </>
  ) : (
    <>
      {job.location && (
        <span>
          <MapPin size={17} aria-hidden="true" />
          {job.location}
        </span>
      )}
      <span>{t(job.delivery_type)}</span>
    </>
  );
  const exportActions = (
    <DismissiblePanel
      key={navigationKey}
      className="job-related-menu job-export-menu"
      id="assignment-data"
      onToggle={(event) => {
        if (event.currentTarget.open) setExportOpened(true);
      }}
    >
      <summary className="button button-secondary">
        {t("assignmentExportMenu")}
        <ChevronDown size={16} aria-hidden="true" />
      </summary>
      <div className="job-export-options">
        <AssignmentViewExport session={session!} jobId={job.id} />
        {exportOpened && online && (canEditStaffJob || canExportJson) && (
          <Suspense fallback={<Loading />}>
            {canEditStaffJob && (
              <RecordPlanningTool
                session={session!}
                kind="job"
                id={job.id}
                showNewAssignmentLink={canExportJson}
              />
            )}
            {canExportJson && (
              <CourseJsonExport
                session={session!}
                title={job.title}
                jobId={job.id}
              />
            )}
          </Suspense>
        )}
      </div>
    </DismissiblePanel>
  );
  return (
    <>
      <BackLink companyDispatchOnly={companyDispatchOnly} />
      <div className="section-stack job-detail-sections">
        <header className="page-heading job-detail-toolbar">
          <div className="job-detail-heading">
            <h1>{job.title}</h1>
            <JobDetailLabels job={job} confirmed={confirmedClaims} />
          </div>
          {companyDispatchOnly && (
            <div className="page-actions job-related-actions">
              {exportActions}
              {courseDetails && (
                <Button asChild variant="secondary">
                  <Link to={courseDetails}>
                    {t("jobRelated:courseDetails")}
                  </Link>
                </Button>
              )}
            </div>
          )}
          {!companyDispatchOnly && (
            <JobRelatedNavigation
              actor={session!.user.id}
              jobId={job.id}
              actions={
                <>
                  <div className="job-detail-edit" ref={setEditButtonTarget} />
                  {courseDetails && (
                    <Button asChild variant="secondary">
                      <Link to={courseDetails}>
                        {t("jobRelated:courseDetails")}
                      </Link>
                    </Button>
                  )}
                  {exportActions}
                </>
              }
            />
          )}
        </header>
        {personalAssignment && (
          <section
            className="panel job-personal-assignment"
            aria-label={t("jobRelated:personalAssignment")}
          >
            <h2>{t("jobRelated:personalAssignment")}</h2>
            <div className="page-actions">
              <Button asChild variant="secondary">
                <Link to={`/calendar?assignment=${encodeURIComponent(job.id)}`}>
                  {t("viewCalendar")}
                </Link>
              </Button>
              {!job.company_internal && (
                <Button asChild variant="secondary">
                  <Link
                    to={`/finance?claim=${encodeURIComponent(personalAssignment.id)}`}
                  >
                    {t("jobRelated:assignmentBilling")}
                  </Link>
                </Button>
              )}
            </div>
            <div className="form-actions">
              <JobSickDay
                key={personalAssignment.id}
                claim={personalAssignment}
                zone={job.time_zone}
              />
            </div>
            <JobWithdrawalPanel
              key={job.id}
              jobId={job.id}
              zone={job.time_zone}
              compact
            />
          </section>
        )}
        {showTermsPanel && !personalAssignment && !claimDetail.isPending && (
          <JobWithdrawalPanel
            key={job.id}
            jobId={job.id}
            zone={job.time_zone}
          />
        )}
      </div>
      <div className="section-stack job-detail-content">
        <div
          className={
            showTermsPanel
              ? "job-detail-summary job-detail-summary-with-terms"
              : "job-detail-summary"
          }
        >
          <section className="panel job-detail-schedule">
            <h2 id="job-schedule-heading">{sessionLabel}</h2>
            <div className="inline-meta">
              {online && !companyDispatchOnly && !job.delivery_summary ? (
                <Suspense fallback={deliveryFallback}>
                  <OfferDeliverySummary
                    actor={session!.user.id}
                    id={job.id}
                    fallback={deliveryFallback}
                  />
                </Suspense>
              ) : (
                deliveryFallback
              )}
              {sessions.length > 0 && (
                <span>{t("sessionCount", { count: sessions.length })}</span>
              )}
            </div>
            {period && (
              <div className="job-delivery-period">
                <h3>{lifeText("deliveryPeriod")}</h3>
                <p>
                  {period}
                  {zone !== job.time_zone && ` · ${job.time_zone}`}
                </p>
              </div>
            )}
            {verifyingAllocation ? (
              <div role="group" aria-labelledby="job-schedule-heading">
                {!online ? (
                  <Notice>{t("offline")}</Notice>
                ) : claimDetail.isError && !claimDetail.isFetching ? (
                  <ErrorState retry={() => void claimDetail.refetch()} />
                ) : (
                  <Loading />
                )}
              </div>
            ) : (
              <p className="muted">
                {t("timezone")}: {zone}
              </p>
            )}
            {sessions.length > 0 && (
              <SessionScroll label={sessionLabel}>
                <ol className="session-list">
                  {sessions.map((s) => (
                    <li key={s.id}>
                      <CalendarDays size={18} aria-hidden="true" />
                      <div>
                        <strong>
                          {dateTimeRange(
                            s.starts_at,
                            s.ends_at,
                            i18n.language,
                            zone,
                          )}
                        </strong>
                        {zone !== job.time_zone && (
                          <small>
                            {dateTimeRange(
                              s.starts_at,
                              s.ends_at,
                              i18n.language,
                              job.time_zone,
                            )}
                            {" · "}
                            {job.time_zone}
                          </small>
                        )}
                      </div>
                    </li>
                  ))}
                </ol>
              </SessionScroll>
            )}
          </section>
          {/* Both terms and dates use the same verified allocation before either is shown. */}
          {showTermsPanel && (
            <aside
              className="panel job-terms-panel"
              aria-labelledby="job-terms-heading"
            >
              <h2 id="job-terms-heading">
                {t(ownClaim ? "termsSnapshot" : "terms")}
              </h2>
              {job.company_internal && <p>{t("platform:internalStaffing")}</p>}
              {(!job.company_internal || ownClaim) && (
                <div className="job-terms-fee">
                  <p className="eyebrow">
                    {!ownClaim && canManageStaffJob
                      ? lifeText("offeredLecturerFee")
                      : i18n.getFixedT(
                          i18n.language,
                          "platform",
                        )("lecturerShare")}
                  </p>
                  <div className="amount">
                    {terms.total_amount === null
                      ? i18n.getFixedT(
                          i18n.language,
                          "platform",
                        )("privateCompensation")
                      : money(
                          terms.total_amount,
                          terms.currency,
                          i18n.language,
                        )}
                  </div>
                  {terms.amount !== null &&
                    terms.rate_unit !== "fixed_total" && (
                      <p>
                        {money(terms.amount, terms.currency, i18n.language)}{" "}
                        {t(terms.rate_unit)}
                      </p>
                    )}
                  {personalAssignment && !job.company_internal && (
                    <Suspense fallback={null}>
                      <TrainingAssignmentCompensation
                        actor={session!.user.id}
                        claimId={personalAssignment.id}
                      />
                    </Suspense>
                  )}
                </div>
              )}
              <div className="job-terms-agreement">
                <p className="preserve-text">{terms.terms}</p>
                <small className="muted">
                  {t("termsVersion")} {terms.terms_version}
                </small>
              </div>
              {job.claim_deadline && (
                <p>
                  {t("claimDeadline")}:{" "}
                  {dateTime(job.claim_deadline, i18n.language, zone)}
                </p>
              )}
              {ownClaim ? (
                <Notice>
                  <CheckCircle2 size={20} />
                  {t("confirmed")}
                </Notice>
              ) : allowsClaim && job.status === "published" ? (
                <>
                  <p>{t("claimHelp")}</p>
                  {assignmentConflict && (
                    <Notice kind="error">{t("claim_conflict")}</Notice>
                  )}
                  {online &&
                    !availabilityCheckFailed &&
                    (claimDetail.isPending ||
                      (assignments.isPending && assignments.isFetching)) && (
                      <p className="muted" role="status">
                        {t("jobRelated:checkingAvailability")}
                      </p>
                    )}
                  {availabilityCheckFailed && (
                    <Notice kind="error">
                      <p>{t("claimAvailabilityUnavailable")}</p>
                      <Button
                        variant="secondary"
                        disabled={
                          !online ||
                          jobs.isFetching ||
                          claimDetail.isFetching ||
                          assignments.isFetching
                        }
                        onClick={() => {
                          if (invalidSchedule) void jobs.refetch();
                          if (claimDetail.isError) void claimDetail.refetch();
                          if (assignments.isError) void assignments.refetch();
                        }}
                      >
                        {t("retryClaimAvailability")}
                      </Button>
                    </Notice>
                  )}
                  <label className="checkbox-label">
                    <input
                      type="checkbox"
                      checked={accepted === consent}
                      onChange={(e) =>
                        setAccepted(e.target.checked ? consent : null)
                      }
                    />
                    <span>{t("acceptTerms")}</span>
                  </label>
                  <Button
                    className="full-width"
                    onClick={() => claim.mutate()}
                    disabled={
                      accepted !== consent ||
                      assignmentConflict ||
                      !claimDetail.isSuccess ||
                      !canCheckOverlap ||
                      !online ||
                      claim.isPending ||
                      (!job.company_internal &&
                        (job.amount === null || job.total_amount === null))
                    }
                  >
                    {t(claim.isPending ? "claiming" : "claim")}
                  </Button>
                </>
              ) : trainingBlock ? (
                <Suspense fallback={<Loading />}>
                  <ImportedBlockResponse
                    actor={session!.user.id}
                    detail={trainingBlock}
                  />
                </Suspense>
              ) : checkImportedBlock && online && importedBlock.isError ? (
                <ErrorState retry={() => void importedBlock.refetch()} />
              ) : checkImportedBlock && online && importedBlock.isPending ? (
                <Loading />
              ) : null}
              {claim.isError && <Notice kind="error">{t("error")}</Notice>}
              {result && result !== "confirmed" && (
                <Notice kind="error">
                  {result === "already_assigned"
                    ? lifeText("alreadyAssigned")
                    : t(resultKey)}
                </Notice>
              )}
              {ownClaim && !personalAssignment && (
                <Button variant="secondary" asChild>
                  <Link
                    to={`/calendar?assignment=${encodeURIComponent(job.id)}`}
                  >
                    {t("viewCalendar")}
                  </Link>
                </Button>
              )}
            </aside>
          )}
        </div>
        <div className="section-stack job-detail-sections">
          {ordinaryJob && permissions.data?.includes("jobs.manage") && (
            <>
              <div
                ref={setPriceSection}
                hidden={!!pricingTarget}
                className="panel job-detail-disclosures"
              />
              {createPortal(
                <JobPricingPanel key={job.id} job={job} />,
                priceHost,
              )}
            </>
          )}
          {(description.trim() || trainingBlock || !companyDispatchOnly) && (
            <section className="panel job-detail-description">
              {description.trim() && (
                <div>
                  <h2>{t("description")}</h2>
                  <DescriptionText key={job.id} text={description} />
                </div>
              )}
              {trainingBlock && (
                <Suspense fallback={<Loading />}>
                  <ImportedBlockSummary detail={trainingBlock} />
                </Suspense>
              )}
              {ordinaryJob && !companyDispatchOnly && (
                <JobBuildingBlockReference
                  jobId={job.id}
                  canManage={permissions.data?.includes("jobs.manage") ?? false}
                />
              )}
              {!companyDispatchOnly &&
                (job.job_requirements.length > 0 ||
                  (teaching && !administrator)) && (
                  <>
                    <h2>{t("requirements")}</h2>
                    {job.job_requirements.length ? (
                      <div className="tags">
                        {job.job_requirements.map((r) => (
                          <span key={r.topic_id} className="badge">
                            {topics.data?.find((t) => t.id === r.topic_id)?.[
                              i18n.language.startsWith("de")
                                ? "label_de"
                                : "label_en"
                            ] ?? t("expertise")}
                          </span>
                        ))}
                      </div>
                    ) : (
                      <p>{t("noRequirements")}</p>
                    )}
                    {teaching && !administrator && (
                      <p>{t("courseTakeoverRequirements")}</p>
                    )}
                  </>
                )}
            </section>
          )}
          {ordinaryJob && (
            <JobLifecyclePanel
              key={job.id}
              job={job}
              dispatchOnly={companyDispatchOnly}
              editButtonTarget={editButtonTarget}
              pricingTargetRef={
                permissions.data?.includes("jobs.manage")
                  ? setPricingTarget
                  : undefined
              }
              correctionAction={correctionAction}
            />
          )}
          {trainingBlock && (
            <Suspense fallback={<Loading />}>
              {trainingBlock.management && (
                <ImportedBlockManagement
                  key={`${job.id}:${trainingBlock.version}`}
                  actor={session!.user.id}
                  detail={trainingBlock}
                />
              )}
              <ImportedBlockDocuments detail={trainingBlock} />
            </Suspense>
          )}
          {!companyDispatchOnly && (
            <>
              <JobBriefing
                jobId={job.id}
                archived={job.status === "archived"}
                deferred={isMarketplaceOffer}
                managementHint={
                  permissions.data?.includes("jobs.manage") ?? false
                }
              />
              {ordinaryJob && (
                <JobDocuments
                  jobId={job.id}
                  canManage={permissions.data?.includes("jobs.manage") ?? false}
                />
              )}
              {isMarketplaceOffer || openedOfferDiscussion ? (
                <details
                  className="panel job-detail-disclosure job-data-tools job-offer-discussion"
                  onToggle={({ currentTarget }) => {
                    // Keep the thread mounted after opening so closing the
                    // disclosure preserves the draft and pending replies.
                    if (currentTarget.open) setOpenedOfferDiscussion(true);
                  }}
                >
                  <summary>{t("jobRelated:offerDiscussion")}</summary>
                  {openedOfferDiscussion && (
                    <ResourceComments kind="job" resourceId={job.id} />
                  )}
                </details>
              ) : (
                <ResourceComments kind="job" resourceId={job.id} />
              )}
              {ownClaim && (
                <section
                  className="job-amendments"
                  aria-label={t("assignmentChanges")}
                >
                  <Suspense fallback={<Loading />}>
                    <AssignmentAmendments
                      actor={session!.user.id}
                      claimId={ownClaim.id}
                    />
                  </Suspense>
                </section>
              )}
            </>
          )}
          {__PORTAL_INTERNAL_EDITION__ &&
            roles.isSuccess &&
            roles.data.includes("client") && (
              <Suspense fallback={null}>
                <CompanyAssignmentChanges
                  key={job.id}
                  jobId={job.id}
                  ownedDispatch={companyDispatchOnly}
                />
              </Suspense>
            )}
        </div>
      </div>
    </>
  );
}
