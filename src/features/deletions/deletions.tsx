/** Permanent deletion uses a reviewed server preview and acknowledged resumable operation. */
import {
  createContext,
  type MouseEvent,
  type ReactNode,
  useContext,
  useEffect,
  useId,
  useRef,
  useState,
} from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { useAuth } from "../auth/auth-context";
import { refreshCourseContactViews } from "../operations/course-contact-cache";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import {
  ErrorState,
  Field,
  Loading,
  Notice,
  PageHeading,
} from "../../components/common";
import {
  isDatabasePermissionDenied,
  readFailure,
} from "../../lib/database-errors";
import { useOnline } from "../../lib/online";
import {
  confirmDeletion,
  deletionAccessQuery,
  type DeletionAttempt,
  deletionAttemptsQuery,
  deletionContactChoicesQuery,
  deletionDenied,
  type DeletionOperation,
  type DeletionPreview,
  deletionPreviewQuery,
  deletionReceiptsQuery,
  deletionResourcesQuery,
  refreshAfterDeletion,
  reassignOrganisationContact,
  resumeDeletion,
} from "./api";
import "./i18n";
import "./deletions.css";

type Target = {
  kind: string;
  id: string;
  label: string;
  linkedJobs?: readonly { id: string; title: string }[];
  linkedRuns?: (close: () => void) => ReactNode;
  onReviewSessions?: () => void;
};
const DialogContext = createContext<((target: Target) => void) | null>(null);

/** Keep a confirmed operation visible when its original resource row disappears. */
export function PermanentDeletionProvider({
  children,
}: {
  children: ReactNode;
}) {
  const { session } = useAuth();
  const actor = session!.user.id;
  const [target, setTarget] = useState<(Target & { actor: string }) | null>(
    null,
  );
  return (
    <DialogContext.Provider value={(value) => setTarget({ ...value, actor })}>
      {children}
      <OperationReceipts
        actor={actor}
        open={(value) => setTarget({ ...value, label: "", actor })}
      />
      {target?.actor === actor && (
        <AuthorizedDialog
          key={`${actor}:${target.kind}:${target.id}`}
          actor={actor}
          target={target}
          close={() =>
            setTarget((current) =>
              current?.actor === actor &&
              current.kind === target.kind &&
              current.id === target.id
                ? null
                : current,
            )
          }
        />
      )}
    </DialogContext.Provider>
  );
}

/** Keep incomplete cleanup reachable after closing a dialog or changing routes. */
function OperationReceipts({
  actor,
  open,
}: {
  actor: string;
  open: (value: { kind: string; id: string }) => void;
}) {
  const { t } = useTranslation("deletions");
  const access = useQuery(deletionAccessQuery(actor));
  const receipts = useQuery({
    ...deletionReceiptsQuery(actor),
    enabled: access.isSuccess && access.data.kinds.length > 0,
  });
  const attempts = useQuery(deletionAttemptsQuery(actor));
  const pending = receipts.data.filter(
    (operation) =>
      operation.status !== "completed" &&
      access.data?.kinds.includes(operation.kind),
  );
  const uncertain = attempts.data.filter(
    (attempt) =>
      access.data?.kinds.includes(attempt.plan.kind) &&
      !pending.some(
        (operation) =>
          operation.kind === attempt.plan.kind &&
          operation.id === attempt.plan.id,
      ),
  );
  if (
    access.isError ||
    deletionDenied(receipts.error) ||
    (!pending.length && !uncertain.length)
  )
    return null;
  return (
    <aside
      className="deletion-operation-receipts"
      aria-label={t("pendingOperations")}
    >
      {uncertain.map((attempt) => (
        <div key={attempt.request}>
          <p>{t("uncertain")}</p>
          <Button variant="secondary" onClick={() => open(attempt.plan)}>
            {t("resume")}
          </Button>
        </div>
      ))}
      {pending.map((operation) => (
        <div key={operation.operation_id}>
          <p>{t(operation.status)}</p>
          <small>{t("operation", { id: operation.operation_id })}</small>
          <Button variant="secondary" onClick={() => open(operation)}>
            {t("resume")}
          </Button>
        </div>
      ))}
    </aside>
  );
}

function deletionAccessDenied(error: unknown) {
  if (deletionDenied(error) || isDatabasePermissionDenied(error)) return true;
  const failure = readFailure(error);
  return failure?.key === "readForbidden" || failure?.key === "readSession";
}

/** Render a contextual action only under a current server-provided deletion capability. */
export function PermanentDeleteAction({
  shortLabel,
  ...target
}: Target & { shortLabel?: boolean }) {
  const { kind, id } = target;
  const { session } = useAuth();
  const actor = session!.user.id;
  const { t } = useTranslation("deletions");
  const access = useQuery(deletionAccessQuery(actor));
  const online = useOnline();
  const launch = useContext(DialogContext);
  const [local, setLocal] = useState<string | null>(null);
  if (access.isError && !deletionAccessDenied(access.error)) {
    const code =
      readFailure(access.error)?.code ??
      (access.error instanceof Error &&
      /^[a-z0-9_]{1,40}$/i.test(access.error.message)
        ? access.error.message
        : "service_unavailable");
    return (
      <Button
        type="button"
        variant="ghost"
        size="sm"
        disabled={!online || access.isFetching}
        title={`${t("error")} (${code})`}
        aria-label={t("accessRetryNamed", {
          name: targetLabel(target, t),
          code,
        })}
        onClick={() => void access.refetch()}
      >
        {t("accessRetry")}
      </Button>
    );
  }
  const allowed = !access.isError && access.data?.kinds.includes(kind);
  if (!allowed) return null;
  const actionKey = !shortLabel
    ? "action"
    : kind === "course_template"
      ? "deleteTemplate"
      : kind === "course_run"
        ? "deleteCourseRun"
        : "shortAction";
  const namedKey = !shortLabel
    ? "actionNamed"
    : kind === "course_template"
      ? "deleteTemplateNamed"
      : kind === "course_run"
        ? "deleteCourseRunNamed"
        : "shortActionNamed";
  return (
    <>
      <Button
        type="button"
        variant="danger"
        disabled={!online}
        aria-label={t(namedKey, {
          name: targetLabel(target, t),
        })}
        onClick={() => (launch ? launch(target) : setLocal(actor))}
      >
        {t(actionKey)}
      </Button>
      {local === actor && (
        <AuthorizedDialog
          key={`${actor}:${kind}:${id}`}
          actor={actor}
          target={target}
          close={() =>
            setLocal((current) => (current === actor ? null : current))
          }
        />
      )}
    </>
  );
}

/** Revocation immediately unmounts the preview, confirmation draft and operation details. */
function AuthorizedDialog({
  actor,
  target,
  close,
}: {
  actor: string;
  target: Target;
  close: () => void;
}) {
  const access = useQuery(deletionAccessQuery(actor));
  const receipts = useQuery(deletionReceiptsQuery(actor));
  const { t } = useTranslation("deletions");
  const [revoked, setRevoked] = useState<string>();
  const unavailable =
    access.isError ||
    deletionDenied(receipts.error) ||
    (access.data && !access.data.kinds.includes(target.kind));
  // Drop the reviewed scope immediately. A later background refresh must
  // never reopen it or restore a previously typed confirmation.
  if (unavailable && !revoked) {
    const error = access.error ?? receipts.error;
    setRevoked(
      error?.message === "authentication_required"
        ? "signInAgain"
        : access.isError && !deletionDenied(error)
          ? "error"
          : "denied",
    );
  }
  if (revoked)
    return (
      <Notice kind="error">
        {t(revoked)}
        <Button variant="secondary" onClick={close}>
          {t("cancel")}
        </Button>
      </Notice>
    );
  if (unavailable || !access.data) return null;
  return <DeletionDialog actor={actor} target={target} close={close} />;
}

/** Translate known table/root labels without presenting internal schema names as product copy. */
function resourceLabel(
  kind: string,
  t: ReturnType<typeof useTranslation>["t"],
) {
  const raw = kind.split(".").at(-1) ?? kind;
  const aliases: Record<string, string> = {
    protected_payment_history: "protectedPaymentHistory",
    audit_attributions: "auditAttributions",
    released_chat_ownership: "releasedChatOwnership",
    pending_personal_deletions: "pendingPersonalDeletions",
    user_roles: "roleAssignments",
    lecturer_topics: "expertiseEntries",
    profile_details: "profileDetails",
    profile_avatars: "avatarSelections",
    notifications: "notificationEntries",
    notification_preferences: "notificationPreferences",
    delivery_preferences: "deliveryPreferences",
    dashboard_preferences: "dashboardPreferences",
    staff_contact_visibility: "contactVisibility",
    push_subscriptions: "pushSubscriptions",
    calendar_subscriptions: "calendarSubscriptions",
    personal_favourites: "personalFavourites",
    job_waitlist: "jobWaitlist",
    course_notebooks: "courseNotebooks",
    course_resource_acknowledgements: "courseResourceAcknowledgements",
    notification_email_outbox: "emailDeliveries",
    customer_order_receipts: "customerOrderReceipts",
    notification_push_outbox: "pushDeliveries",
    teaching_preparation: "teachingPreparation",
    client_request_briefs: "clientRequestBriefs",
    client_request_revisions: "clientRequestRevisions",
    pending_external_deliveries: "pendingExternalDeliveries",
    attention_preferences: "attentionPreferences",
    welcome_progress: "welcomeProgress",
    chat_members: "chatMemberships",
    message_reactions: "messageReactions",
    client_organisation_memberships: "companyMemberships",
    invitation_requests: "invitationRecords",
    claim_events: "assignmentHistory",
    job_lifecycle_requests: "jobChangeRecords",
    job_briefings: "jobBriefings",
    job_matching_requirements: "jobMatchingRequirements",
    job_publication_plans: "jobPublicationPlans",
    job_publication_invitees: "jobPublicationInvitees",
    job_publication_requests: "jobPublicationRequests",
    training_offer_creator_drafts: "jobCreatorDrafts",
    training_assignment_delivery: "assignmentDeliverySnapshots",
    assignment_removal_appeals: "assignmentRemovalAppeals",
    partial_teaching_replacements: "partialTeachingReplacements",
    lecturer_expenses: "lecturerExpenses",
    job_briefing_requests: "jobBriefingRequests",
    client_course_requests: "companyCourseRequests",
    job_commission_offers: "jobPricingRecords",
    job_dispatch: "jobDispatchRecords",
    course_offer_mail_publications: "jobPublicationEmailRecords",
    claim_revenue_ledger: "assignmentPricingRecords",
    company_lecturer_decisions: "companyLecturerDecisions",
    emergency_assignment_days: "emergencyAssignmentDays",
    assignment_withdrawals: "assignmentWithdrawals",
    assignment_withdrawal_commands: "assignmentWithdrawalCommands",
    job_substitutions: "jobSubstitutions",
    replacement_offers: "replacementOffers",
    replacement_requests: "replacementOfferRequests",
    course_run_job_requests: "courseJobRecords",
    organisation_private_details: "organisationDetails",
    course_template_topics: "courseTopicAssignments",
    chat_message_revisions: "messageRevisions",
    chat_content_versions: "messageVersions",
    chat_mention_versions: "mentionRecords",
    chat_mention_requests: "mentionOperations",
    document_organisation: "fileOrganisation",
    saved_job_views: "saved_job_view",
    announcement_revisions: "announcementVersions",
    announcement_publications: "announcementPublications",
    announcement_acknowledgements: "announcementAcknowledgements",
    announcement_requests: "announcementOperations",
    portal_announcements: "announcement",
    global_event_requests: "calendarChangeRecords",
    qualification_states: "qualificationStates",
    qualification_evidence: "qualificationEvidence",
    qualification_events: "qualificationHistory",
    qualification_requests: "qualificationOperations",
    forum_post_revisions: "forumPostVersions",
    forum_subscriptions: "forumSubscriptions",
    forum_reports: "forumReports",
    building_blocks: "building_block",
    profiles: "account",
    users: "account",
    documents: "document",
    document_versions: "versions",
    jobs: "job",
    job_sessions: "jobSessions",
    job_requirements: "jobRequirements",
    job_claims: "assignment",
    assignment_sessions: "assignmentSessions",
    organisations: "organisation",
    organisation_contacts: "organisation_contact",
    course_workspace_settings: "courseContactSettings",
    course_creator_drafts: "courseCreatorDrafts",
    training_course_delivery: "courseDeliverySettings",
    training_session_delivery: "sessionDeliverySettings",
    course_prepared_days: "coursePreparationConfirmations",
    course_teaching_outlines: "courseTeachingOutlines",
    course_lesson_log_versions: "courseLessonLogVersions",
    course_enrolments: "courseEnrolments",
    course_attendance: "courseAttendance",
    course_attendance_evidence: "courseAttendanceEvidence",
    course_evaluations: "courseEvaluations",
    course_exam_results: "courseExamResults",
    teaching_timesheets: "teachingTimesheets",
    support_tickets: "supportTickets",
    company_dispatch_settings: "companyDispatchContactSettings",
    course_templates: "course_template",
    course_runs: "course_run",
    course_sessions: "course_session",
    course_weighted_policies: "courseWeightedPolicies",
    topics: "topic",
    wiki_pages: "wiki_page",
    wiki_revisions: "revisions",
    forum_threads: "forum_thread",
    forum_posts: "forum_post",
    chat_rooms: "chat_room",
    messages: "message",
    resource_comments: "resource_comment",
    course_reviews: "course_review",
    announcements: "announcement",
    global_events: "global_event",
    contracts: "contract",
    invoices: "invoice",
    invoice_items: "invoiceItems",
    payment_records: "payment",
    personal_events: "personal_event",
    lecturer_availability: "availability",
  };
  // Include the relation identifier for an as-yet untranslated dependency,
  // so an operator can distinguish it from other blockers in the same preview.
  return t(aliases[raw] ?? raw, {
    defaultValue: t("linkedRecordType", { type: raw }),
  });
}

/** Put actual server blockers first and use their resource names, before listing the prospective scope. */
function DeletionBlockers({ plan }: { plan: DeletionPreview }) {
  const { t } = useTranslation("deletions");
  if (!plan.blockers.length) return null;
  return (
    <Notice kind="error">
      <div className="deletion-blockers">
        <strong>{t("blockers")}</strong>
        <ul>
          {plan.blockers.map(({ kind, count }, index) => (
            <li key={index}>
              {t("count", { name: resourceLabel(kind, t), count })}
            </li>
          ))}
        </ul>
        {plan.kind === "course_template" &&
          plan.blockers.some(
            ({ kind }) => kind.split(".").at(-1) === "course_runs",
          ) && <p>{t("templateRunsBlocked")}</p>}
        {plan.kind === "organisation_contact" &&
          !plan.contact_reassignment &&
          plan.blockers.some(({ kind }) =>
            ["course_workspace_settings", "company_dispatch_settings"].includes(
              kind.split(".").at(-1) ?? kind,
            ),
          ) && <p>{t("replaceContactBeforeDeletion")}</p>}
      </div>
    </Notice>
  );
}

/** Open only the independent cases that the server permits this actor to review. */
function CourseReferenceLinks({
  references,
  close,
}: {
  references: NonNullable<DeletionPreview["course_reference_links"]>;
  close: () => void;
}) {
  const { t } = useTranslation("deletions");
  function follow(event: MouseEvent<HTMLAnchorElement>) {
    if (
      !event.defaultPrevented &&
      event.button === 0 &&
      !event.altKey &&
      !event.ctrlKey &&
      !event.metaKey &&
      !event.shiftKey
    )
      close();
  }
  return (
    <section className="deletion-reference-links">
      <h4>{t("courseReferenceTitle")}</h4>
      <p>{t("courseReferenceHelp")}</p>
      <ul>
        {references.support_ticket_ids.map((id, index) => (
          <li key={id}>
            <Link to={`/admin/platform/support/${id}`} onClick={follow}>
              {references.support_ticket_ids.length === 1
                ? t("courseReferenceSupport")
                : t("courseReferenceSupportNumber", { number: index + 1 })}
            </Link>
          </li>
        ))}
        {references.enquiry_id && (
          <li>
            <Link to={`/enquiries/${references.enquiry_id}`} onClick={follow}>
              {t("courseReferenceEnquiry")}
            </Link>
          </li>
        )}
      </ul>
    </section>
  );
}

/** Show the server's per-course impact after its blockers inside a batch review. */
export function DeletionImpactList({
  plan,
  close,
}: {
  plan: DeletionPreview;
  close: () => void;
}) {
  const { t } = useTranslation("deletions");
  return (
    <>
      <DeletionBlockers plan={plan} />
      {plan.blockers.length > 0 && <strong>{t("plannedImpact")}</strong>}
      <ul>
        {Object.entries(plan.counts)
          .filter(([, count]) => count > 0)
          .map(([kind, count]) => (
            <li key={kind}>
              {t("count", { name: resourceLabel(kind, t), count })}
            </li>
          ))}
      </ul>
      {plan.course_reference_links && (
        <CourseReferenceLinks
          references={plan.course_reference_links}
          close={close}
        />
      )}
    </>
  );
}

/** Localise generated metadata labels while leaving authored names unchanged. */
function targetLabel(
  target: Target,
  t: ReturnType<typeof useTranslation>["t"],
) {
  return target.label === `${target.kind} ${target.id}`
    ? `${resourceLabel(target.kind, t)} ${target.id}`
    : target.label;
}

type ContactAssignmentImpact = NonNullable<
  DeletionPreview["contact_reassignment"]
>;
const clearContactChoice = "clear";

/** Present the exact assignments and the candidates included with the reviewed plan. */
function ContactReassignment({
  actor,
  planId,
  impact,
  disabled,
  apply,
}: {
  actor: string;
  planId: string;
  impact: ContactAssignmentImpact;
  disabled: boolean;
  apply: (replacementId: string | null) => void;
}) {
  const { t } = useTranslation("deletions");
  const field = useId();
  const [choice, setChoice] = useState(
    !impact.has_more && impact.replacements.length === 1
      ? impact.replacements[0].id
      : "",
  );
  const [search, setSearch] = useState("");
  const [page, setPage] = useState({
    search: "",
    after: null as string | null,
  });
  const fetchChoices = impact.has_more && Boolean(page.search || page.after);
  const choices = useQuery({
    ...deletionContactChoicesQuery(actor, planId, page.search, page.after),
    enabled: fetchChoices && !disabled,
  });
  const options = fetchChoices
    ? (choices.data?.items ?? [])
    : impact.replacements;
  const next = fetchChoices
    ? choices.data?.next_cursor
    : impact.has_more
      ? options.at(-1)?.id
      : null;
  const replacement = options.find(({ id }) => id === choice);
  const loading = fetchChoices && choices.isFetching;
  const select = useRef<HTMLSelectElement>(null);
  const reviewNewChoices = useRef(false);
  useEffect(() => {
    if (!reviewNewChoices.current || loading || disabled) return;
    reviewNewChoices.current = false;
    select.current?.focus();
  }, [page, loading, disabled]);
  const setChoicePage = (nextPage: typeof page) => {
    reviewNewChoices.current = true;
    setChoice("");
    setPage(nextPage);
  };
  const clearing = choice === clearContactChoice;
  const counts = {
    courses: impact.course_count,
    defaults: impact.company_default_count,
  };
  return (
    <section
      className="deletion-contact-reassignment"
      aria-labelledby={field + "-heading"}
    >
      <h4 id={field + "-heading"}>{t("contactReassignmentTitle")}</h4>
      <p>{t("contactReassignmentImpact", counts)}</p>
      {impact.has_more && (
        <form
          className="deletion-contact-filter"
          onSubmit={(event) => {
            event.preventDefault();
            setChoicePage({ search: search.trim(), after: null });
          }}
        >
          <Field id={field + "-search"} label={t("contactSearch")}>
            <input
              type="search"
              maxLength={120}
              value={search}
              disabled={disabled}
              onChange={(event) => setSearch(event.currentTarget.value)}
            />
          </Field>
          <Button
            type="submit"
            variant="secondary"
            disabled={disabled || loading}
          >
            {t("contactSearchAction")}
          </Button>
        </form>
      )}
      <Field
        id={field}
        label={t("contactReplacement")}
        hint={t("contactReplacementHelp")}
      >
        <select
          ref={select}
          value={choice}
          onChange={(event) => setChoice(event.currentTarget.value)}
          disabled={disabled || loading}
        >
          <option value="">{t("contactSelectReplacement")}</option>
          {options.map(({ id, name }) => (
            <option key={id} value={id}>
              {name}
            </option>
          ))}
          <option value={clearContactChoice}>{t("contactClearOption")}</option>
        </select>
      </Field>
      {fetchChoices && !loading && choices.isError && (
        <Notice kind="error">{t("contactSearchError")}</Notice>
      )}
      {fetchChoices && choices.isSuccess && options.length === 0 && (
        <p role="status">{t("contactSearchEmpty")}</p>
      )}
      {(next || page.search || page.after) && (
        <div className="page-actions">
          {(page.search || page.after) && (
            <Button
              type="button"
              variant="secondary"
              disabled={disabled || loading}
              onClick={() => {
                setSearch("");
                setChoicePage({ search: "", after: null });
              }}
            >
              {t("contactShowFirst")}
            </Button>
          )}
          {next && (
            <Button
              type="button"
              variant="secondary"
              disabled={disabled || loading}
              onClick={() =>
                setChoicePage({ search: page.search, after: next })
              }
            >
              {t("contactShowMore")}
            </Button>
          )}
        </div>
      )}
      <Button
        type="button"
        variant="secondary"
        disabled={disabled || loading || (!clearing && !replacement)}
        onClick={() => {
          if (clearing) apply(null);
          else if (replacement) apply(replacement.id);
        }}
      >
        {t(clearing ? "contactConfirmClear" : "contactConfirmReplacement")}
      </Button>
    </section>
  );
}

/** Freeze each confirmation to its reviewed plan; retries never generate another request ID. */
function DeletionDialog({
  actor,
  target,
  close,
}: {
  actor: string;
  target: Target;
  close: () => void;
}) {
  const { t } = useTranslation("deletions");
  const client = useQueryClient();
  const online = useOnline();
  const [attempt, setAttempt] = useState<DeletionAttempt | null>(
    () =>
      client
        .getQueryData<DeletionAttempt[]>(deletionAttemptsQuery(actor).queryKey)
        ?.find(
          (value) =>
            value.plan.kind === target.kind && value.plan.id === target.id,
        ) ?? null,
  );
  const [operation, setOperation] = useState<DeletionOperation | null>(
    () =>
      client
        .getQueryData<DeletionOperation[]>(
          deletionReceiptsQuery(actor).queryKey,
        )
        ?.find(
          (value) =>
            value.kind === target.kind &&
            value.id === target.id &&
            value.status !== "completed",
        ) ?? null,
  );
  const preview = useQuery({
    ...deletionPreviewQuery(actor, target.kind, target.id),
    refetchOnMount: "always",
    enabled: operation === null && attempt === null,
  });
  const [text, setText] = useState("");
  const [checked, setChecked] = useState(false);
  const [expired, setExpired] = useState(false);
  const [rejected, setRejected] = useState(false);
  const request = useRef({
    plan: attempt?.plan.plan_id ?? "",
    id: attempt?.request ?? crypto.randomUUID(),
  });
  const change = useMutation({
    mutationFn: async () => {
      if (operation) return resumeDeletion(operation);
      if (attempt) return confirmDeletion(attempt.plan, attempt.request);
      const plan = preview.data;
      if (
        !plan ||
        !plan.can_confirm ||
        plan.blockers.length ||
        text !== "DELETE" ||
        !checked
      )
        throw new Error("confirmation_required");
      if (
        request.current.plan !== plan.plan_id &&
        Date.parse(plan.expires_at) <= Date.now()
      ) {
        setExpired(true);
        throw new Error("preview_expired");
      }
      if (request.current.plan !== plan.plan_id)
        request.current = { plan: plan.plan_id, id: crypto.randomUUID() };
      const next = { plan, request: request.current.id };
      setAttempt(next);
      client.setQueryData<DeletionAttempt[]>(
        deletionAttemptsQuery(actor).queryKey,
        (previous = []) => [
          ...previous.filter(
            (value) =>
              value.plan.kind !== plan.kind || value.plan.id !== plan.id,
          ),
          next,
        ],
      );
      return confirmDeletion(plan, next.request);
    },
    onSuccess: async (result) => {
      await client.cancelQueries({
        queryKey: deletionReceiptsQuery(actor).queryKey,
      });
      setOperation(result);
      setAttempt(null);
      client.setQueryData<DeletionAttempt[]>(
        deletionAttemptsQuery(actor).queryKey,
        (previous = []) =>
          previous.filter(
            (value) =>
              value.plan.kind !== result.kind || value.plan.id !== result.id,
          ),
      );
      client.setQueryData<DeletionOperation[]>(
        deletionReceiptsQuery(actor).queryKey,
        (previous = []) => [
          ...previous.filter(
            (value) => value.operation_id !== result.operation_id,
          ),
          result,
        ],
      );
      // The exact server receipt is complete. Refresh affected views in the
      // background so slow catalogue or dashboard requests cannot hold it open.
      if (result.status === "completed") void refreshAfterDeletion(client);
    },
    onError: (error) => {
      if (
        !operation &&
        error instanceof Error &&
        ["invalid_request", "deletion_conflict"].includes(error.message)
      ) {
        setAttempt(null);
        setRejected(true);
        client.setQueryData<DeletionAttempt[]>(
          deletionAttemptsQuery(actor).queryKey,
          (previous = []) =>
            previous.filter(
              (value) =>
                value.plan.kind !== target.kind || value.plan.id !== target.id,
            ),
        );
      }
      if (deletionDenied(error)) {
        // The worker may have persisted the operation before execution was
        // denied. Retain the request ID and look for the authoritative receipt.
        void client.invalidateQueries({
          queryKey: deletionReceiptsQuery(actor).queryKey,
        });
        void client.invalidateQueries({
          queryKey: ["deletions", "access", actor],
        });
      }
    },
  });
  const reload = async () => {
    setText("");
    setChecked(false);
    setExpired(false);
    setRejected(false);
    change.reset();
    await preview.refetch();
  };
  const stillOpen = useRef(false);
  useEffect(() => {
    stillOpen.current = true;
    return () => {
      stillOpen.current = false;
    };
  }, []);
  const reassignment = useMutation({
    mutationFn: ({
      plan,
      replacementId,
    }: {
      plan: DeletionPreview;
      replacementId: string | null;
    }) => reassignOrganisationContact(plan, replacementId),
    onSuccess: async () => {
      if (!stillOpen.current) return;
      // The reassignment receipt cannot confirm deletion. The same target needs
      // an entirely fresh preview before the final acknowledgement can be entered.
      await Promise.all([
        reload(),
        refreshCourseContactViews(client, actor),
        client.invalidateQueries({
          queryKey: ["company-class-directory", actor],
        }),
      ]);
    },
    onError: (error) => {
      if (stillOpen.current && deletionDenied(error)) {
        void client.invalidateQueries({
          queryKey: deletionAccessQuery(actor).queryKey,
        });
      }
    },
  });
  const result = reassignment.data;
  const busy = change.isPending || reassignment.isPending;
  const impactHeading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    if (result && preview.isSuccess && !preview.isFetching && !busy)
      impactHeading.current?.focus();
  }, [busy, preview.isFetching, preview.isSuccess, result]);
  const denial = [
    change.error,
    reassignment.error,
    !operation && !attempt ? preview.error : null,
  ].find(deletionDenied);
  const refreshReview = () => {
    if (reassignment.isError) reassignment.reset();
    return reload();
  };
  return (
    <Dialog
      open
      closeDisabled={busy}
      onOpenChange={(value) => {
        if (!value && !busy) close();
      }}
      title={t(target.kind === "job" ? "jobTitle" : "title")}
      description={t("irreversible")}
    >
      <div className="permanent-deletion-dialog">
        {denial ? (
          <Notice kind="error">
            {t(
              denial.message === "authentication_required"
                ? "signInAgain"
                : "denied",
            )}
            {target.kind === "course_template" &&
              denial.message === "permission_required" && (
                <p>{t("templateAccess")}</p>
              )}
            {change.isError && <p>{t("verifyOperation")}</p>}
          </Notice>
        ) : change.isPending ? (
          <p role="status" className="deletion-pending">
            {t("confirming")}
          </p>
        ) : operation ? (
          <>
            {operation.status === "pending" ? (
              <p role="status" className="deletion-pending">
                {t("pending")}
              </p>
            ) : (
              <Notice
                kind={operation.status === "failed" ? "error" : "success"}
              >
                {t(operation.status)}
              </Notice>
            )}
            <p className="muted">
              {t("operation", { id: operation.operation_id })}
            </p>
            {operation.status !== "completed" && (
              <Button
                type="button"
                disabled={!online || busy}
                onClick={() => change.mutate()}
              >
                {t("resume")}
              </Button>
            )}
          </>
        ) : attempt ? (
          <>
            <p role="status">{t("uncertain")}</p>
            <Button
              type="button"
              disabled={!online || busy}
              onClick={() => change.mutate()}
            >
              {t("resume")}
            </Button>
          </>
        ) : preview.isPending || preview.isFetching ? (
          <p role="status" className="deletion-pending">
            {t("previewLoading")}
          </p>
        ) : preview.isError ? (
          <ErrorState
            error={preview.error}
            retry={() => void refreshReview()}
          />
        ) : (
          <>
            <h3>{targetLabel(preview.data, t)}</h3>
            <DeletionBlockers plan={preview.data} />
            {result && (
              <Notice>
                {t("contactReassignmentSaved", {
                  courses: result.course_count,
                  defaults: result.company_default_count,
                })}
              </Notice>
            )}
            {reassignment.isPending && (
              <p role="status" className="deletion-pending">
                {t("contactReassignmentSaving")}
              </p>
            )}
            {reassignment.isError && (
              <Notice kind="error">
                {t(
                  reassignment.error instanceof Error &&
                    ["deletion_conflict", "invalid_request"].includes(
                      reassignment.error.message,
                    )
                    ? "contactReassignmentStale"
                    : "contactReassignmentFailed",
                )}
              </Notice>
            )}
            <h4 ref={impactHeading} tabIndex={result ? -1 : undefined}>
              {t(
                preview.data.can_confirm && !preview.data.blockers.length
                  ? "impact"
                  : "plannedImpact",
              )}
            </h4>
            <dl className="deletion-counts">
              {Object.entries(preview.data.counts)
                .filter(([, count]) => count > 0)
                .map(([kind, count]) => (
                  <div key={kind}>
                    <dt>{resourceLabel(kind, t)}</dt>
                    <dd>{count}</dd>
                  </div>
                ))}
            </dl>
            {preview.data.kind === "organisation_contact" &&
              preview.data.blockers.length > 0 &&
              preview.data.contact_reassignment && (
                <ContactReassignment
                  key={preview.data.plan_id}
                  actor={actor}
                  planId={preview.data.plan_id}
                  impact={preview.data.contact_reassignment}
                  disabled={!online || busy || expired || reassignment.isError}
                  apply={(replacementId) => {
                    const plan = preview.data;
                    if (!online || busy || expired || reassignment.isError)
                      return;
                    if (Date.parse(plan.expires_at) <= Date.now()) {
                      setExpired(true);
                      return;
                    }
                    reassignment.mutate({ plan, replacementId });
                  }}
                />
              )}
            {preview.data.course_reference_links && (
              <CourseReferenceLinks
                references={preview.data.course_reference_links}
                close={close}
              />
            )}
            {target.kind === "course_run" &&
              preview.data.can_confirm &&
              (preview.data.counts["public.job_claims"] > 0 ||
                preview.data.counts["public.chat_rooms"] > 0) && (
                <p>{t("courseDeliveryCascade")}</p>
              )}
            {target.kind === "course_run" &&
              preview.data.blockers.length > 0 &&
              Boolean(target.linkedJobs?.length) && (
                <section>
                  <h4>{t("linkedAssignments")}</h4>
                  <p>{t("linkedAssignmentsHelp")}</p>
                  <ul>
                    {target.linkedJobs?.map((job) => (
                      <li key={job.id}>
                        <Link to={`/jobs/${job.id}`} onClick={close}>
                          {job.title}
                        </Link>
                      </li>
                    ))}
                  </ul>
                </section>
              )}
            {target.onReviewSessions &&
              preview.data.blockers.some(
                ({ kind }) => kind.split(".").at(-1) === "course_sessions",
              ) && (
                <section>
                  <p>{t("courseSessionsHelp")}</p>
                  <Button
                    type="button"
                    variant="secondary"
                    onClick={() => {
                      close();
                      target.onReviewSessions?.();
                    }}
                  >
                    {t("reviewCourseSessions")}
                  </Button>
                </section>
              )}
            {preview.data.blockers.some(
              ({ kind }) => kind.split(".").at(-1) === "course_runs",
            ) && target.linkedRuns?.(close)}
            {preview.data.can_confirm && !preview.data.blockers.length && (
              <>
                {target.kind === "course_run" &&
                  preview.data.counts["public.course_sessions"] > 0 && (
                    <p>{t("courseDatesIncluded")}</p>
                  )}
                <label className="deletion-ack">
                  <input
                    type="checkbox"
                    checked={checked}
                    disabled={busy}
                    onChange={(event) => setChecked(event.target.checked)}
                  />
                  {t(target.kind === "job" ? "acknowledgeJob" : "acknowledge")}
                </label>
                <Field
                  id="permanent-deletion-confirmation"
                  label={t("typeDelete")}
                >
                  <input
                    id="permanent-deletion-confirmation"
                    autoComplete="off"
                    value={text}
                    disabled={busy}
                    onChange={(event) => setText(event.target.value)}
                  />
                </Field>
                <Button
                  type="button"
                  variant="danger"
                  disabled={
                    !online ||
                    !checked ||
                    text !== "DELETE" ||
                    busy ||
                    expired ||
                    rejected
                  }
                  onClick={() => change.mutate()}
                >
                  {t("confirm")}
                </Button>
              </>
            )}
            {!preview.data.can_confirm && !preview.data.blockers.length && (
              <Notice>{t("blocked")}</Notice>
            )}
            {expired && <Notice kind="error">{t("expires")}</Notice>}
            {(expired ||
              change.isError ||
              !preview.data.can_confirm ||
              preview.data.blockers.length > 0) && (
              <Button
                type="button"
                variant="secondary"
                disabled={!online || busy}
                onClick={() => void refreshReview()}
              >
                {t("reload")}
              </Button>
            )}
          </>
        )}
        {change.isError && !expired && !denial && (
          <Notice kind="error">
            {t(rejected ? "reviewChanged" : "error")}
          </Notice>
        )}
        <Button
          type="button"
          variant="secondary"
          disabled={busy}
          onClick={close}
        >
          {t("cancel")}
        </Button>
      </div>
    </Dialog>
  );
}

/** Bounded current-authority resource metadata list shared by administration and companies. */
function ResourceList({ actor, kind }: { actor: string; kind: string }) {
  const { t } = useTranslation("deletions");
  const [search, setSearch] = useState("");
  const [cursor, setCursor] = useState<string | null>(null);
  const resources = useQuery(
    deletionResourcesQuery(actor, kind, search, cursor),
  );
  return (
    <section className="panel permanent-deletion-list">
      <Field id={`deletion-search-${kind}`} label={t("search")}>
        <input
          id={`deletion-search-${kind}`}
          type="search"
          maxLength={120}
          value={search}
          onChange={(event) => {
            setSearch(event.target.value);
            setCursor(null);
          }}
        />
      </Field>
      {resources.isPending ? (
        <Loading />
      ) : resources.isError ? (
        <ErrorState retry={() => void resources.refetch()} />
      ) : (
        <>
          {resources.data.items.length ? (
            <ul>
              {resources.data.items.map((target) => (
                <li key={`${target.kind}:${target.id}`}>
                  <div>
                    <strong>{targetLabel(target, t)}</strong>
                    {target.owner_label && <small>{target.owner_label}</small>}
                  </div>
                  {target.can_delete ? (
                    <PermanentDeleteAction {...target} />
                  ) : (
                    <span className="badge">{t("protected")}</span>
                  )}
                </li>
              ))}
            </ul>
          ) : (
            <p>{t("empty")}</p>
          )}
          <div className="form-actions">
            {cursor && (
              <Button variant="secondary" onClick={() => setCursor(null)}>
                {t("previous")}
              </Button>
            )}
            {resources.data.next_cursor && (
              <Button
                variant="secondary"
                onClick={() => setCursor(resources.data.next_cursor)}
              >
                {t("next")}
              </Button>
            )}
          </div>
        </>
      )}
    </section>
  );
}

export function DeletionsPage() {
  const { session } = useAuth();
  const actor = session!.user.id;
  const { t } = useTranslation("deletions");
  const access = useQuery(deletionAccessQuery(actor));
  const [kind, setKind] = useState("");
  const selected = access.data?.kinds.includes(kind)
    ? kind
    : (access.data?.kinds[0] ?? "");
  return (
    <>
      <PageHeading title={t("title")} description={t("intro")} />
      {access.isPending ? (
        <Loading />
      ) : access.isError ? (
        <ErrorState retry={() => void access.refetch()} />
      ) : !access.data.can_admin ? (
        <Notice>{t("denied")}</Notice>
      ) : (
        <>
          <section className="panel">
            <Field id="deletion-kind" label={t("kind")}>
              <select
                id="deletion-kind"
                value={selected}
                onChange={(event) => setKind(event.target.value)}
              >
                {access.data.kinds.map((value) => (
                  <option key={value} value={value}>
                    {resourceLabel(value, t)}
                  </option>
                ))}
              </select>
            </Field>
          </section>
          {selected && (
            <ResourceList
              key={`${actor}:${selected}`}
              actor={actor}
              kind={selected}
            />
          )}
        </>
      )}
    </>
  );
}
