import { SessionScroll } from "../../components/session-scroll";
import { useRequestKey } from "../../lib/request-key";
import { PermanentDeleteAction } from "../deletions/deletions";
import { deletionAccessQuery } from "../deletions/api";
/**
 * Explicit offer metadata and cancellation actions. Confirmation state retains
 * reviewed version/request ID; background changes must not silently authorize an action.
 */
import {
  lazy,
  Suspense,
  type ReactNode,
  type FormEvent,
  useState,
} from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "react-router-dom";
import { createPortal } from "react-dom";
import { JobBriefing } from "./briefing";
import { commissionAccessQuery } from "../commercial/commission-api";
import { useTranslation } from "react-i18next";
import { DateTime } from "luxon";
import { Trash2 } from "lucide-react";
import { useAuth } from "../auth/auth-context";
import {
  compareScheduleInstants,
  dateTime,
  zonedInstantForEdit,
} from "../../lib/dates";
import { useOnline } from "../../lib/online";
import { portalInternalEdition } from "../../lib/installation-brand";
import type { Job } from "../../lib/types";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { PublicationReviewDialog } from "./publication-review-dialog";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import {
  cancelAssignment,
  jobDispatchOptionsQuery,
  type JobDispatchContact,
  lifecycleQuery,
  manageOffer,
  refreshJobState,
  saveJobDispatch,
} from "./lifecycle-api";
import "./lifecycle-i18n";
import "./lifecycle.css";
import { ManualAssignment } from "./manual-assignment";
import { topicsQuery } from "../../lib/queries";
import { selectableTopics } from "../taxonomy/selection";
import { localSessionTime, resolveJobSessions } from "./session-schedule";
import { orgQuery } from "../operations/data";
import { JobClassFeedback } from "../operations/company-class-feedback";
import { briefingWebUrl } from "./briefing-api";

/** Derive the shared lifecycle action's exact input contract instead of maintaining a second parameter definition. */
type OfferInput = Parameters<typeof manageOffer>[0];
/** Frozen action/version for deliberate cancellation, reopening or copy confirmation. */
type ConfirmationAction =
  { kind: "cancel"; claim: string } | { kind: "reopen" | "duplicate" };
type Confirmation = ConfirmationAction & { version: number };

/** Load capabilities/lifecycle, retain confirmation input and execute explicit management actions. */
const JobPublicationWindow = lazy(() =>
  import("./job-publication-window").then(({ JobPublicationWindow }) => ({
    default: JobPublicationWindow,
  })),
);

const AssignmentMatchingRequirements = lazy(() =>
  import("./matching-preferences").then(
    ({ AssignmentMatchingRequirements }) => ({
      default: AssignmentMatchingRequirements,
    }),
  ),
);

export function JobLifecyclePanel({
  job,
  dispatchOnly = false,
  editButtonTarget,
  correctionAction,
  pricingTargetRef,
}: {
  job: Job;
  dispatchOnly?: boolean;
  editButtonTarget?: HTMLElement | null;
  correctionAction?: ReactNode;
  pricingTargetRef?: (node: HTMLDivElement | null) => void;
}) {
  const { session } = useAuth();
  const { t, i18n } = useTranslation("jobLifecycle");
  const online = useOnline();
  const client = useQueryClient();
  const navigate = useNavigate();
  const state = useQuery(lifecycleQuery(session!.user.id, job.id));
  const deletion = useQuery({
    ...deletionAccessQuery(session!.user.id),
    enabled:
      state.isSuccess &&
      !dispatchOnly &&
      (state.data.can_manage || state.data.claims.length > 0),
  });
  const pricing = useQuery({
    ...commissionAccessQuery(session!.user.id),
    enabled: Boolean(
      editButtonTarget &&
      (state.data?.can_edit || state.data?.can_edit_metadata),
    ),
  });
  const [confirmation, setConfirmation] = useState<Confirmation | null>(null);
  const [publication, setPublication] = useState<{
    title: string;
    version: number;
  } | null>(null);
  const [reason, setReason] = useState("");
  const [reopenDeadline, setReopenDeadline] = useState("");
  const [reopenDeadlineOriginal, setReopenDeadlineOriginal] = useState<{
    value: string;
    instant: string | null;
  }>({ value: "", instant: null });
  const [copyTitle, setCopyTitle] = useState(job.title);
  const [editing, setEditing] = useState(false);
  const [editSection, setEditSection] = useState<
    "details" | "briefing" | "allocation" | "pricing"
  >("details");
  const request = useRequestKey();
  const change = useMutation({
    mutationFn: async (
      input: Omit<OfferInput, "request"> | { claim: string; reason: string },
    ) => {
      const key = request.forInput(JSON.stringify(input));
      return "claim" in input
        ? cancelAssignment(input.claim, input.reason, key)
        : manageOffer({ ...input, request: key });
    },
    onSuccess: async (result, input) => {
      setConfirmation(null);
      setPublication(null);
      setEditing(false);
      if ("action" in input && input.action === "duplicate")
        navigate(`/jobs/${result}`);
      await refreshJobState(client);
    },
  });
  if (state.isPending) return <Loading />;
  if (state.isError) return <ErrorState retry={() => void state.refetch()} />;
  const info = state.data;
  const canEditDetails = info.can_edit || info.can_edit_metadata;
  const canEdit = canEditDetails || Boolean(correctionAction);
  const canShowPricing =
    pricingTargetRef &&
    pricing.isSuccess &&
    (job.company_internal
      ? job.status === "filled" && pricing.data.can_manage_gross
      : pricing.data.can_manage_gross ||
        (info.can_edit && pricing.data.can_manage_own_course_pricing));
  const hasConfirmedLecturer =
    info.claims.some((claim) => claim.status === "confirmed") ||
    (info.confirmed_count ?? 0) > 0;
  const canAssign =
    info.can_manage &&
    (job.status === "published" || info.can_assign_unpublished) &&
    !hasConfirmedLecturer;
  const needsPublication =
    info.can_manage &&
    job.status === "draft" &&
    !canAssign &&
    !hasConfirmedLecturer;
  const dispatch = (
    <JobDispatchSummary
      job={job}
      organisationId={info.organisation_id}
      classId={info.class_id}
      className={info.class_name}
      meetingUrl={info.meeting_url}
      contact={!editButtonTarget || dispatchOnly ? info.dispatch_contact : null}
      version={info.version}
      editable={
        info.can_edit_dispatch === true && !(info.can_manage && info.can_edit)
      }
    />
  );
  if (dispatchOnly || (!info.can_manage && !info.claims.length)) {
    const confirmedLecturers = dispatchOnly
      ? info.claims.filter(
          (claim) =>
            claim.status === "confirmed" &&
            claim.lecturer_id &&
            claim.lecturer_id !== session!.user.id,
        )
      : [];
    const lecturerLinks = confirmedLecturers.length > 0 && (
      <section className="job-life-group" aria-label={t("dispatchLecturers")}>
        <h3>{t("dispatchLecturers")}</h3>
        <ul className="job-life-history">
          {confirmedLecturers.map((claim) => (
            <li key={claim.id}>
              <div className="job-life-history-head">
                <strong>{claim.lecturer_name}</strong>
              </div>
              <div className="job-life-actions job-life-claim-actions">
                <Button asChild size="sm" variant="secondary">
                  <Link
                    to={`/chats?contact=${encodeURIComponent(claim.lecturer_id)}`}
                  >
                    {t("messageLecturer")}
                  </Link>
                </Button>
                <Button asChild size="sm" variant="ghost">
                  <Link to={`/people/${encodeURIComponent(claim.lecturer_id)}`}>
                    {t("lecturerProfileCv")}
                  </Link>
                </Button>
              </div>
            </li>
          ))}
        </ul>
      </section>
    );
    return info.can_edit_dispatch || confirmedLecturers.length > 0 ? (
      <section className="panel job-lifecycle">
        {dispatch}
        {lecturerLinks}
      </section>
    ) : (
      dispatch
    );
  }
  const cancelled = info.claims.some((claim) => claim.status === "cancelled");
  const canDelete = deletion.isSuccess && deletion.data.kinds.includes("job");
  const canReopen =
    cancelled && !hasConfirmedLecturer && job.status !== "published";
  const canChangeStatus =
    !hasConfirmedLecturer && (!cancelled || job.status !== "archived");
  const canReviewPublication =
    info.can_manage &&
    (job.status === "draft" || job.status === "archived") &&
    !cancelled &&
    canChangeStatus;
  const publicationChanged =
    publication !== null &&
    (!canReviewPublication || publication.version !== info.version);
  const hasOfferActions =
    canDelete ||
    (info.can_manage &&
      (canReopen ||
        canChangeStatus ||
        info.can_duplicate ||
        (!editButtonTarget && canEdit)));
  const publicationOptions = info.can_manage && portalInternalEdition && (
    <Suspense fallback={null}>
      <JobPublicationWindow actor={session!.user.id} job={job.id} />
    </Suspense>
  );
  const openConfirmation = (action: ConfirmationAction) => {
    setReason("");
    // Retain the exact instant behind an ambiguous fall-back wall time until the user edits it.
    const deadline = job.claim_deadline
      ? DateTime.fromISO(job.claim_deadline)
          .setZone(job.time_zone)
          .toFormat("yyyy-MM-dd'T'HH:mm")
      : "";
    setReopenDeadline(deadline);
    setReopenDeadlineOriginal({ value: deadline, instant: job.claim_deadline });
    setCopyTitle(job.title);
    change.reset();
    setConfirmation({ ...action, version: info.version });
  };
  const confirm = (event: FormEvent) => {
    event.preventDefault();
    if (!confirmation) return;
    if (confirmation.kind === "cancel")
      change.mutate({ claim: confirmation.claim, reason: reason.trim() });
    else
      change.mutate({
        job: job.id,
        action: confirmation.kind === "duplicate" ? "duplicate" : "reopen",
        version: confirmation.version,
        payload:
          confirmation.kind === "duplicate"
            ? { title: copyTitle.trim() }
            : {
                reason: reason.trim(),
                claim_deadline: zonedInstantForEdit(
                  reopenDeadline,
                  job.time_zone,
                  reopenDeadlineOriginal.value,
                  reopenDeadlineOriginal.instant,
                ),
              },
      });
  };
  const editForm =
    canEditDetails &&
    editing &&
    (info.can_edit ? (
      <EditOffer
        key={job.id}
        job={job}
        canEditSchedule={info.can_edit_schedule === true}
        version={info.version}
        organisationId={info.organisation_id}
        canReassignCompany={info.can_reassign_company === true}
        canEditDispatch={info.can_edit_dispatch === true}
        classId={info.class_id}
        pending={change.isPending}
        save={(input) => change.mutate(input)}
      />
    ) : (
      <EditOfferMetadata
        key={job.id}
        job={job}
        version={info.version}
        disabled={!online || change.isPending}
        save={(input) => change.mutate(input)}
      />
    ));
  const editorPending = change.isPending;
  const editButton = (label: string) => (
    <Button
      variant="secondary"
      disabled={!online || editorPending}
      onClick={() => {
        change.reset();
        setEditSection("details");
        setEditing(!editing);
      }}
    >
      {label}
    </Button>
  );
  const claimHistory = info.claims.length > 0 && (
    <section className="job-life-group">
      <h3>{t("assignmentHistory")}</h3>
      <ol className="job-life-history">
        {info.claims.map((claim) => {
          const canReplace =
            info.can_manage && info.replaceable_claim_ids?.includes(claim.id);
          const canCancel =
            claim.can_cancel &&
            info.can_manage &&
            claim.lecturer_id !== session!.user.id;
          return (
            <li key={claim.id}>
              <div className="job-life-history-head">
                <strong>{claim.lecturer_name}</strong>
                <span className="badge">{t(claim.status)}</span>
                <small>
                  {dateTime(claim.created_at, i18n.language, job.time_zone)}
                </small>
              </div>
              {claim.events
                .filter((event) => event.type === "cancelled")
                .map((event) => (
                  <p className="preserve-text" key={event.created_at}>
                    {event.reason}
                  </p>
                ))}
              {(canReplace || canCancel) && (
                <div className="job-life-actions job-life-claim-actions">
                  {canReplace && (
                    <ManualAssignment
                      jobId={job.id}
                      version={info.version}
                      replacement={{
                        claimId: claim.id,
                        lecturer: claim.lecturer_name,
                      }}
                    />
                  )}
                  {canCancel && (
                    <Button
                      variant="secondary"
                      disabled={!online || change.isPending}
                      onClick={() =>
                        openConfirmation({
                          kind: "cancel",
                          claim: claim.id,
                        })
                      }
                    >
                      {t("cancel")}
                    </Button>
                  )}
                </div>
              )}
            </li>
          );
        })}
      </ol>
    </section>
  );
  const staffingControls = (canAssign || needsPublication) && (
    <section className="job-life-group">
      <h3>{t("staffingHeading")}</h3>
      {canAssign && (
        <div className="job-life-actions">
          <ManualAssignment jobId={job.id} version={info.version} />
        </div>
      )}
      {needsPublication && (
        <p className="muted">{t("publishBeforeAssigning")}</p>
      )}
    </section>
  );
  const changeError = change.isError && (
    <Notice kind="error">
      {typeof change.error === "object" &&
      "code" in change.error &&
      change.error.code === "40001"
        ? t("stale")
        : t("failed")}
    </Notice>
  );
  return (
    <section
      id="job-allocation"
      tabIndex={-1}
      className="panel job-lifecycle"
      aria-label={t("heading")}
    >
      {editButtonTarget &&
        canEdit &&
        createPortal(editButton(t("editAssignment")), editButtonTarget)}
      {editButtonTarget && (
        <Dialog
          open={Boolean(editing && canEdit)}
          onOpenChange={(open) => {
            if (!editorPending) setEditing(open);
          }}
          title={t("editAssignment")}
          description={t("editAssignmentHelp")}
          returnFocusTo={editButtonTarget.querySelector("button")}
          closeDisabled={editorPending}
          wide
        >
          <div
            className="page-actions job-editor-actions"
            role="group"
            aria-label={t("editSectionsAria")}
          >
            <Button
              type="button"
              aria-pressed={editSection === "details"}
              variant={editSection === "details" ? "default" : "secondary"}
              disabled={editorPending}
              onClick={() => setEditSection("details")}
            >
              {t("editTabDetails")}
            </Button>
            <Button
              type="button"
              aria-pressed={editSection === "briefing"}
              variant={editSection === "briefing" ? "default" : "secondary"}
              disabled={editorPending}
              onClick={() => setEditSection("briefing")}
            >
              {t("editReference")}
            </Button>
            <Button
              type="button"
              aria-pressed={editSection === "allocation"}
              variant={editSection === "allocation" ? "default" : "secondary"}
              disabled={editorPending}
              onClick={() => setEditSection("allocation")}
            >
              {t("manageAllocation")}
            </Button>
            {canShowPricing && (
              <Button
                type="button"
                aria-pressed={editSection === "pricing"}
                variant={editSection === "pricing" ? "default" : "secondary"}
                disabled={editorPending}
                onClick={() => setEditSection("pricing")}
              >
                {t("editPricing")}
              </Button>
            )}
          </div>
          <div hidden={editSection !== "details"}>
            {editForm}
            {correctionAction && (
              <div className="job-life-actions">{correctionAction}</div>
            )}
            {changeError}
            {!info.can_edit &&
              editing &&
              canEditDetails &&
              !correctionAction && (
                <p className="muted">{t("scheduleLocked")}</p>
              )}
          </div>
          {editing && editSection === "briefing" && (
            <JobBriefing
              jobId={job.id}
              archived={job.status === "archived"}
              managementHint={info.can_manage}
              embedded
            />
          )}
          {editing && editSection === "allocation" && (
            <div className="section-stack">
              <JobDispatchSummary
                job={job}
                organisationId={info.organisation_id}
                classId={info.class_id}
                className={info.class_name}
                meetingUrl={info.meeting_url}
                contact={info.dispatch_contact}
                version={info.version}
                editable={info.can_edit_dispatch === true}
                embedded
              />
              {claimHistory}
              {staffingControls}
              {!info.claims.length && info.can_manage && <p>{t("empty")}</p>}
            </div>
          )}
          {canShowPricing && editSection === "pricing" && (
            <div ref={pricingTargetRef} className="job-editor-price" />
          )}
        </Dialog>
      )}
      <h2>{t("heading")}</h2>
      {dispatch}
      {!editButtonTarget &&
        info.can_manage &&
        info.can_edit &&
        info.can_reassign_company &&
        !editing && (
          <div className="page-actions">
            <Button
              type="button"
              variant="secondary"
              disabled={!online || change.isPending}
              onClick={() => setEditing(true)}
            >
              {t("changeCompany")}
            </Button>
          </div>
        )}
      {info.class_id &&
        info.claims.some(
          (claim) =>
            claim.lecturer_id === session!.user.id &&
            claim.status === "confirmed",
        ) && (
          <JobClassFeedback
            actor={session!.user.id}
            jobId={job.id}
            classId={info.class_id}
          />
        )}
      {!editButtonTarget && editForm}
      {(!editing || !editButtonTarget) && changeError}
      {change.isSuccess && <Notice>{t("saved")}</Notice>}
      {cancelled && <p className="muted">{t("frozen")}</p>}
      {claimHistory}
      {!info.claims.length && info.can_manage && <p>{t("empty")}</p>}
      {staffingControls}
      {portalInternalEdition && info.can_manage && online && (
        <Suspense fallback={null}>
          <AssignmentMatchingRequirements
            actor={session!.user.id}
            job={job.id}
            draft={job.status === "draft"}
          />
        </Suspense>
      )}
      {hasOfferActions ? (
        <section className="job-life-group">
          <h3>{t("offerActionsHeading")}</h3>
          <div className="job-life-actions">
            {info.can_manage && (
              <>
                {!editButtonTarget &&
                  canEdit &&
                  editButton(info.can_edit ? t("edit") : t("editAssignment"))}
                {cancelled
                  ? canReopen && (
                      <Button
                        onClick={() => openConfirmation({ kind: "reopen" })}
                        disabled={!online || change.isPending}
                      >
                        {t("reopen")}
                      </Button>
                    )
                  : canChangeStatus &&
                    (["draft", "published", "archived"] as const)
                      .filter((status) => status !== job.status)
                      .map((action) => (
                        <Button
                          key={action}
                          variant="secondary"
                          disabled={!online || change.isPending}
                          onClick={() => {
                            if (
                              action === "published" &&
                              canReviewPublication
                            ) {
                              change.reset();
                              setPublication({
                                title: job.title,
                                version: info.version,
                              });
                              return;
                            }
                            change.mutate({
                              job: job.id,
                              action,
                              version: info.version,
                            });
                          }}
                        >
                          {t(
                            action === "published" && canReviewPublication
                              ? "reviewPublication"
                              : action,
                          )}
                        </Button>
                      ))}
                {cancelled && canChangeStatus && (
                  <Button
                    variant="secondary"
                    disabled={!online || change.isPending}
                    onClick={() =>
                      change.mutate({
                        job: job.id,
                        action: "archived",
                        version: info.version,
                      })
                    }
                  >
                    {t("archived")}
                  </Button>
                )}
                {info.can_duplicate && (
                  <Button
                    variant="secondary"
                    onClick={() => openConfirmation({ kind: "duplicate" })}
                    disabled={!online || change.isPending}
                  >
                    {t("duplicate")}
                  </Button>
                )}
              </>
            )}
            {canDelete && (
              <div className="job-life-danger-actions">
                <PermanentDeleteAction
                  kind="job"
                  id={job.id}
                  label={job.title}
                />
              </div>
            )}
          </div>
          {publicationOptions}
        </section>
      ) : (
        publicationOptions
      )}
      <PublicationReviewDialog
        title={publication?.title ?? null}
        online={online}
        pending={change.isPending}
        stale={publicationChanged}
        failed={change.isError}
        close={() => setPublication(null)}
        confirm={() => {
          if (publication && !publicationChanged)
            change.mutate({
              job: job.id,
              action: "published",
              version: publication.version,
            });
        }}
      />
      <Dialog
        open={Boolean(confirmation)}
        onOpenChange={(open) => {
          if (!open && !change.isPending) setConfirmation(null);
        }}
        title={t(
          confirmation?.kind === "cancel"
            ? "cancel"
            : confirmation?.kind === "duplicate"
              ? "duplicate"
              : "reopen",
        )}
        description={t(
          confirmation?.kind === "cancel"
            ? "cancelDescription"
            : confirmation?.kind === "duplicate"
              ? "duplicateHelp"
              : "reopenDescription",
        )}
      >
        <form className="job-life-form" onSubmit={confirm}>
          {confirmation?.kind === "cancel" && (
            <p className="muted">{t("help")}</p>
          )}
          {confirmation?.kind === "duplicate" ? (
            <Field id="job-copy-title" label={t("copyTitle")}>
              <input
                id="job-copy-title"
                value={copyTitle}
                maxLength={200}
                required
                onChange={(event) => setCopyTitle(event.target.value)}
              />
            </Field>
          ) : (
            <Field id="job-cancel-reason" label={t("reason")}>
              <textarea
                id="job-cancel-reason"
                value={reason}
                minLength={5}
                maxLength={1000}
                required
                onChange={(event) => setReason(event.target.value)}
              />
            </Field>
          )}
          {confirmation?.kind === "reopen" && (
            <Field
              id="reopen-deadline"
              label={`${t("deadline")} · ${job.time_zone}`}
              hint={t("deadlineZone")}
            >
              <input
                id="reopen-deadline"
                type="datetime-local"
                value={reopenDeadline}
                onChange={(event) => setReopenDeadline(event.target.value)}
              />
            </Field>
          )}
          <Button
            disabled={
              !online ||
              change.isPending ||
              (confirmation?.kind === "duplicate"
                ? !copyTitle.trim()
                : reason.trim().length < 5) ||
              (confirmation?.kind === "reopen" &&
                Boolean(
                  reopenDeadline &&
                  !zonedInstantForEdit(
                    reopenDeadline,
                    job.time_zone,
                    reopenDeadlineOriginal.value,
                    reopenDeadlineOriginal.instant,
                  ),
                ))
            }
          >
            {t(
              confirmation?.kind === "cancel"
                ? "cancelConfirm"
                : confirmation?.kind === "duplicate"
                  ? "duplicate"
                  : "reopen",
            )}
          </Button>
          {change.isError && <Notice kind="error">{t("failed")}</Notice>}
        </form>
      </Dialog>
    </section>
  );
}

function useDispatchOptions(job: string, company: string, enabled: boolean) {
  const { session } = useAuth();
  return useQuery({
    ...jobDispatchOptionsQuery(session!.user.id, job, company),
    enabled: enabled && Boolean(company),
  });
}

function ClassField({
  options,
  value,
  setValue,
  pending,
}: {
  options: ReturnType<typeof useDispatchOptions>;
  value: string;
  setValue: (value: string) => void;
  pending: boolean;
}) {
  const { t } = useTranslation("jobLifecycle");
  if (options.isPending) return <Loading />;
  if (options.isError)
    return <ErrorState retry={() => void options.refetch()} />;
  const selected = options.data.classes.find(({ id }) => id === value);
  const contact = options.data.contact;
  const meeting = briefingWebUrl(selected?.meeting_url ?? "");
  return (
    <>
      <Field id="offer-class" label={t("class")}>
        <select
          id="offer-class"
          value={value}
          onChange={(event) => setValue(event.target.value)}
          disabled={pending}
        >
          <option value="">{t("noClass")}</option>
          {options.data.classes.map(({ id, name }) => (
            <option key={id} value={id}>
              {name}
            </option>
          ))}
        </select>
      </Field>
      <div aria-live="polite">
        <p>
          {t("defaultContact")}:{" "}
          {contact
            ? [contact.name, contact.email, contact.phone]
                .filter(Boolean)
                .join(" · ")
            : t("noDefaultContact")}
        </p>
        <p>
          {t("defaultMeeting")}:{" "}
          {meeting ? (
            <a href={meeting} target="_blank" rel="noopener noreferrer">
              {t("meetingRoom")}
            </a>
          ) : (
            t(selected ? "noDefaultMeeting" : "pickClassForMeeting")
          )}
        </p>
      </div>
    </>
  );
}

/** Present the permitted class and dispatch facts separately from their editing controls. */
function JobDispatchSummary({
  job,
  organisationId,
  classId,
  className,
  meetingUrl,
  contact,
  version,
  editable,
  embedded = false,
}: {
  job: Job;
  organisationId?: string | null;
  classId?: string | null;
  className?: string | null;
  meetingUrl?: string | null;
  contact?: JobDispatchContact | null;
  version: number;
  editable: boolean;
  embedded?: boolean;
}) {
  const { t } = useTranslation("jobLifecycle");
  const online = useOnline();
  const [editing, setEditing] = useState(false);
  const company = organisationId ?? "";
  const meeting = briefingWebUrl(meetingUrl ?? "");
  const contactValues = [
    { field: "name", value: contact?.name },
    { field: "email", value: contact?.email },
    { field: "phone", value: contact?.phone },
  ].filter(({ value }) => value?.trim());
  if (!className && !meeting && !contactValues.length && !(company && editable))
    return null;
  return (
    <section
      className="job-life-dispatch"
      aria-labelledby={embedded ? undefined : "job-dispatch-heading"}
      aria-label={embedded ? t("dispatch") : undefined}
    >
      <div className="job-life-dispatch-heading">
        <h3 id={embedded ? undefined : "job-dispatch-heading"}>
          {t("dispatch")}
        </h3>
        {company && editable && !editing && (
          <Button
            variant="secondary"
            size="sm"
            disabled={!online}
            onClick={() => setEditing(true)}
          >
            {t("editDispatch")}
          </Button>
        )}
      </div>
      <dl className="job-life-dispatch-facts">
        {company && job.customer_name.trim() && (
          <div>
            <dt>{t("dispatchCompany")}</dt>
            <dd>{job.customer_name}</dd>
          </div>
        )}
        {className && (
          <div>
            <dt>{t("dispatchClass")}</dt>
            <dd>{className}</dd>
          </div>
        )}
        {contactValues.length > 0 && (
          <div>
            <dt>{t("companyContact")}</dt>
            <dd>
              {contactValues.map(({ field, value }) => (
                <span key={field}>{value}</span>
              ))}
            </dd>
          </div>
        )}
        {meeting && (
          <div>
            <dt>{t("dispatchMeeting")}</dt>
            <dd>
              <a href={meeting} target="_blank" rel="noopener noreferrer">
                {t("meetingRoom")}
              </a>
            </dd>
          </div>
        )}
      </dl>
      {company && editable && editing && (
        <JobDispatchForm
          jobId={job.id}
          company={company}
          classId={classId}
          version={version}
          close={() => setEditing(false)}
        />
      )}
    </section>
  );
}

function JobDispatchForm({
  jobId,
  company,
  classId,
  version,
  close,
}: {
  jobId: string;
  company: string;
  classId?: string | null;
  version: number;
  close: () => void;
}) {
  const { t } = useTranslation("jobLifecycle");
  const common = useTranslation().t;
  const online = useOnline();
  const client = useQueryClient();
  const options = useDispatchOptions(jobId, company, online);
  const [reviewed] = useState({ classId: classId ?? "", version });
  const [selection, setSelection] = useState(reviewed.classId);
  const save = useMutation({
    mutationFn: (value: string) =>
      saveJobDispatch(jobId, value || null, reviewed.version),
    onSuccess: async () => {
      await refreshJobState(client);
      close();
    },
  });
  const allowed =
    options.isSuccess &&
    (!selection || options.data.classes.some(({ id }) => id === selection));
  const canSave = online && allowed && !save.isPending;
  return (
    <form
      className="job-life-form"
      onSubmit={(event) => {
        event.preventDefault();
        if (canSave) save.mutate(selection);
      }}
    >
      <ClassField
        options={options}
        value={selection}
        setValue={setSelection}
        pending={save.isPending}
      />
      {save.isError && <Notice kind="error">{t("failed")}</Notice>}
      <div className="job-life-actions">
        <Button disabled={!canSave}>
          {t(
            selection === reviewed.classId ? "refreshDispatchDefaults" : "save",
          )}
        </Button>
        <Button
          type="button"
          variant="secondary"
          onClick={close}
          disabled={save.isPending}
        >
          {common("cancel")}
        </Button>
      </div>
    </form>
  );
}

/** Edit allowed metadata against its reviewed version; preserve exact timestamps when their inputs are unchanged. */
function EditOfferMetadata({
  job,
  version,
  disabled,
  save,
}: {
  job: Job;
  version: number;
  disabled: boolean;
  save: (input: Omit<OfferInput, "request">) => void;
}) {
  const { t } = useTranslation("jobLifecycle");
  const [expectedVersion] = useState(version);
  const [title, setTitle] = useState(job.title);
  const [description, setDescription] = useState(job.description);
  return (
    <form
      className="job-life-form"
      onSubmit={(event) => {
        event.preventDefault();
        if (disabled || !title.trim()) return;
        save({
          job: job.id,
          action: "edit_metadata",
          version: expectedVersion,
          payload: { title, description },
        });
      }}
    >
      <Field id="offer-title" label={t("title")}>
        <input
          id="offer-title"
          value={title}
          required
          maxLength={200}
          onChange={(event) => setTitle(event.target.value)}
        />
      </Field>
      <Field
        id="offer-description"
        label={t("description")}
        hint={t("descriptionHint")}
      >
        <textarea
          id="offer-description"
          rows={8}
          value={description}
          maxLength={12000}
          onChange={(event) => setDescription(event.target.value)}
        />
      </Field>
      <Button disabled={disabled || !title.trim()}>{t("save")}</Button>
    </form>
  );
}

function EditOffer({
  job,
  canEditSchedule,
  version,
  organisationId,
  canReassignCompany,
  canEditDispatch,
  classId,
  pending,
  save,
}: {
  job: Job;
  canEditSchedule: boolean;
  version: number;
  organisationId: string | null | undefined;
  canReassignCompany: boolean;
  canEditDispatch: boolean;
  classId?: string | null;
  pending: boolean;
  save: (input: Omit<OfferInput, "request">) => void;
}) {
  const { t, i18n } = useTranslation("jobLifecycle");
  const common = useTranslation().t;
  const topics = useQuery(topicsQuery);
  const [initialTopics] = useState(() =>
    job.job_requirements.map(({ topic_id }) => topic_id),
  );
  const [chosenTopics, setChosenTopics] = useState(initialTopics);
  const [originalSessions] = useState(() =>
    [...job.job_sessions].sort(
      (a, b) => compareScheduleInstants(a.starts_at, b.starts_at) ?? 0,
    ),
  );
  const [initialSessions] = useState(() =>
    originalSessions.map((slot) => ({
      id: slot.id,
      starts_at: localSessionTime(slot.starts_at, job.time_zone),
      ends_at: localSessionTime(slot.ends_at, job.time_zone),
    })),
  );
  const [sessions, setSessions] = useState(initialSessions);
  const sessionsChanged =
    JSON.stringify(sessions) !== JSON.stringify(initialSessions);
  const topicsChanged =
    chosenTopics.length !== initialTopics.length ||
    chosenTopics.some((topic) => !initialTopics.includes(topic));
  const proposedSchedule =
    canEditSchedule && sessionsChanged
      ? resolveJobSessions(sessions, job.time_zone, originalSessions)
      : null;
  const online = useOnline();
  const { session } = useAuth();
  const organisations = useQuery({
    ...orgQuery(session!.user.id),
    enabled: canReassignCompany || Boolean(organisationId),
  });
  const [originalCompany] = useState(organisationId ?? "");
  const [company, setCompany] = useState(originalCompany);
  const [originalClass] = useState(classId ?? "");
  const [chosenClass, setChosenClass] = useState(originalClass);
  const [refreshDispatchDefaults, setRefreshDispatchDefaults] = useState(false);
  const companyChanged = Boolean(
    canReassignCompany && company && company !== originalCompany,
  );
  const editDispatch = canEditDispatch || companyChanged;
  const classChanged =
    editDispatch &&
    (companyChanged ||
      chosenClass !== originalClass ||
      refreshDispatchDefaults);
  const options = useDispatchOptions(job.id, company, online && editDispatch);
  const dispatchValid =
    !classChanged ||
    (options.isSuccess &&
      (!chosenClass ||
        options.data.classes.some(({ id }) => id === chosenClass)));
  // Capture the reviewed version once; a background refresh must not approve a stale draft.
  const [expectedVersion] = useState(version);
  const [title, setTitle] = useState(job.title),
    [description, setDescription] = useState(job.description),
    [location, setLocation] = useState(job.location),
    [terms, setTerms] = useState(job.terms);
  // Keep an unchanged reviewed wall time tied to its exact original instant.
  const [initialDeadline] = useState(() => ({
    value: job.claim_deadline
      ? DateTime.fromISO(job.claim_deadline)
          .setZone(job.time_zone)
          .toFormat("yyyy-MM-dd'T'HH:mm")
      : "",
    instant: job.claim_deadline,
  }));
  const [deadline, setDeadline] = useState(initialDeadline.value);
  const instant = zonedInstantForEdit(
    deadline,
    job.time_zone,
    initialDeadline.value,
    initialDeadline.instant,
  );
  return (
    <form
      className="job-life-form"
      onSubmit={(event) => {
        event.preventDefault();
        if (!dispatchValid || (sessionsChanged && !proposedSchedule)) return;
        save({
          job: job.id,
          action: "edit",
          version: expectedVersion,
          payload: {
            title,
            description,
            location,
            terms,
            ...(companyChanged ? { organisation_id: company } : {}),
            ...(classChanged ? { class_id: chosenClass || null } : {}),
            claim_deadline: instant,
            ...(proposedSchedule ? { sessions: proposedSchedule } : {}),
            ...(topicsChanged ? { topic_ids: chosenTopics } : {}),
          },
        });
      }}
    >
      <Field id="offer-title" label={t("title")}>
        <input
          id="offer-title"
          value={title}
          maxLength={200}
          required
          onChange={(event) => setTitle(event.target.value)}
        />
      </Field>
      <Field
        id="offer-organisation"
        label={t("company")}
        hint={canReassignCompany ? undefined : t("companyFixed")}
      >
        {!canReassignCompany ? (
          <input
            id="offer-organisation"
            readOnly
            value={
              organisations.data?.find(({ id }) => id === originalCompany)
                ?.name ?? (originalCompany ? job.customer_name : t("noCompany"))
            }
          />
        ) : organisations.isPending ? (
          <Loading />
        ) : organisations.isError ? (
          <ErrorState retry={() => void organisations.refetch()} />
        ) : (
          <select
            id="offer-organisation"
            value={company}
            onChange={(event) => {
              const nextCompany = event.target.value;
              setCompany(nextCompany);
              setRefreshDispatchDefaults(false);
              setChosenClass(
                nextCompany === originalCompany ? originalClass : "",
              );
            }}
            disabled={pending}
          >
            {!organisations.data.some(
              (organisation) =>
                organisation.id === originalCompany &&
                !organisation.archived_at,
            ) && (
              <option value={originalCompany} disabled={!originalCompany}>
                {originalCompany ? job.customer_name : t("noCompany")}
              </option>
            )}
            {organisations.data
              .filter((organisation) => !organisation.archived_at)
              .map((organisation) => (
                <option key={organisation.id} value={organisation.id}>
                  {organisation.name}
                </option>
              ))}
          </select>
        )}
      </Field>
      {editDispatch && company && (
        <>
          <ClassField
            options={options}
            value={chosenClass}
            setValue={setChosenClass}
            pending={pending}
          />
          {options.isSuccess &&
            !companyChanged &&
            chosenClass === originalClass && (
              <label className="checkbox-label">
                <input
                  type="checkbox"
                  checked={refreshDispatchDefaults}
                  onChange={(event) =>
                    setRefreshDispatchDefaults(event.target.checked)
                  }
                  disabled={pending}
                />
                {t("refreshDispatchDefaults")}
              </label>
            )}
        </>
      )}
      <Field
        id="offer-description"
        label={t("description")}
        hint={t("descriptionHint")}
      >
        <textarea
          id="offer-description"
          rows={8}
          value={description}
          maxLength={12000}
          onChange={(event) => setDescription(event.target.value)}
        />
      </Field>
      <Field id="offer-location" label={t("location")}>
        <input
          id="offer-location"
          value={location}
          maxLength={500}
          onChange={(event) => setLocation(event.target.value)}
        />
      </Field>
      <fieldset className="offer-schedule-editor">
        <legend>
          {common("sessions")} · {job.time_zone}
        </legend>
        {canEditSchedule ? (
          <>
            <SessionScroll label={common("sessions")}>
              {sessions.map((slot, index) => (
                <div className="session-form-row" key={slot.id}>
                  {(["starts_at", "ends_at"] as const).map((field) => (
                    <Field
                      key={field}
                      id={`offer-${field}-${index}`}
                      label={`${common(field === "starts_at" ? "start" : "end")} ${index + 1}`}
                    >
                      <input
                        id={`offer-${field}-${index}`}
                        type="datetime-local"
                        value={slot[field]}
                        required
                        disabled={pending}
                        onChange={(event) => {
                          const value = event.target.value;
                          setSessions((previous) =>
                            previous.map((row) =>
                              row.id === slot.id
                                ? { ...row, [field]: value }
                                : row,
                            ),
                          );
                        }}
                      />
                    </Field>
                  ))}
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon"
                    disabled={pending || sessions.length === 1}
                    aria-label={`${common("remove")} ${index + 1}`}
                    onClick={() =>
                      setSessions((previous) =>
                        previous.filter((row) => row.id !== slot.id),
                      )
                    }
                  >
                    <Trash2 size={18} aria-hidden="true" />
                  </Button>
                </div>
              ))}
            </SessionScroll>
            <Button
              type="button"
              variant="secondary"
              disabled={pending || sessions.length >= 60}
              onClick={() => {
                const id = crypto.randomUUID();
                setSessions((previous) => [
                  ...previous,
                  { id, starts_at: "", ends_at: "" },
                ]);
              }}
            >
              {common("newSession")}
            </Button>
            {sessionsChanged && !proposedSchedule && (
              <p className="muted">{t("invalidSchedule")}</p>
            )}
          </>
        ) : (
          <p className="muted">{t("scheduleLocked")}</p>
        )}
      </fieldset>
      <details className="offer-topic-picker">
        <summary>
          {common("requirements")} ({chosenTopics.length})
        </summary>
        {topics.isPending ? (
          <Loading />
        ) : topics.isError ? (
          <ErrorState retry={() => void topics.refetch()} />
        ) : (
          <div className="offer-topic-options">
            {selectableTopics(topics.data, initialTopics).map((topic) => (
              <label className="checkbox-label" key={topic.id}>
                <input
                  type="checkbox"
                  checked={chosenTopics.includes(topic.id)}
                  disabled={pending}
                  onChange={(event) => {
                    const checked = event.target.checked;
                    setChosenTopics((current) =>
                      checked
                        ? [...current, topic.id]
                        : current.filter((id) => id !== topic.id),
                    );
                  }}
                />
                {i18n.language.startsWith("de")
                  ? topic.label_de
                  : topic.label_en}
              </label>
            ))}
          </div>
        )}
      </details>
      <Field id="offer-terms" label={t("terms")}>
        <textarea
          id="offer-terms"
          value={terms}
          maxLength={12000}
          onChange={(event) => setTerms(event.target.value)}
        />
      </Field>
      <Field
        id="offer-deadline"
        label={`${t("deadline")} · ${job.time_zone}`}
        hint={t("deadlineZone")}
      >
        <input
          id="offer-deadline"
          type="datetime-local"
          value={deadline}
          onChange={(event) => setDeadline(event.target.value)}
        />
      </Field>
      <Button
        disabled={
          !online ||
          pending ||
          !title.trim() ||
          !dispatchValid ||
          (sessionsChanged && !proposedSchedule) ||
          Boolean(deadline && !instant)
        }
      >
        {t("save")}
      </Button>
    </form>
  );
}
