/** Ticket ownership and current support capability govern replies, internal notes and dedicated format-validated attachments; support never grants unrelated private-resource access. Components render pending, denied and committed outcomes separately and preserve reviewed form state. */
import { useRequestKey } from "../../lib/request-key";
import { useRef, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  Link,
  Navigate,
  useLocation,
  useNavigate,
  useParams,
  useSearchParams,
} from "react-router-dom";
import { useTranslation } from "react-i18next";
import { LifeBuoy, MessageSquare, Upload } from "lucide-react";
import { useAuth } from "../auth/auth-context";
import { requireOnline, useOnline } from "../../lib/online";
import { dateTime } from "../../lib/dates";
import { ResultFilter } from "../../components/result-filter";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import {
  ErrorState,
  Field,
  Loading,
  Notice,
  PageHeading,
} from "../../components/common";
import { acceptedFiles, saveDownload, uploadDocument } from "../files/api";
import {
  createTicket,
  newTicketSchema,
  type SupportAction,
  supportCategories,
  type SupportContext,
  supportContextQuery,
  supportError,
  supportNextStatuses,
  supportStatuses,
  type SupportTicket,
  supportTicketQuery,
  supportTicketsQuery,
  updateTicket,
} from "./api";
import "./i18n";
import "./support.css";

const ownTicketsPath = "/support";
const supportInboxPath = "/admin/platform/support";
const staffQueues = [
  { status: "active", label: "staffActive", tone: "blue" },
  { status: "waiting_for_user", label: "waiting_for_user", tone: "amber" },
  { status: "finished", label: "staffFinished", tone: "mint" },
  { status: "", label: "allTickets", tone: "violet" },
] as const;
const ticketTones = {
  open: "blue",
  in_progress: "violet",
  waiting_for_user: "amber",
  resolved: "mint",
  closed: undefined,
} as const;

/** Use the same closed states for the thread, composer and attachment actions. */
function acceptsReplies(status: SupportTicket["status"]) {
  return status !== "resolved" && status !== "closed";
}

const relatedFields = [
  ["course_run_id", "course", "courses"],
  ["claim_id", "claim", "claims"],
  ["organisation_id", "organisation", "organisations"],
] as const;
type RelatedLinks = Record<(typeof relatedFields)[number][0], string>;

/** Normalize the caller's projected link values for comparison and form inputs. */
function ticketLinks(ticket: SupportTicket): RelatedLinks {
  return {
    course_run_id: ticket.course_run_id ?? "",
    claim_id: ticket.claim_id ?? "",
    organisation_id: ticket.organisation_id ?? "",
  };
}

/** Offer only course/claim/customer choices returned for this actor; identifiers are not an authorisation mechanism. */
function RelatedFields({
  context,
  values,
  onChange,
  disabled,
}: {
  context: SupportContext;
  values: RelatedLinks;
  onChange: (key: keyof RelatedLinks, value: string) => void;
  disabled: boolean;
}) {
  const { t } = useTranslation("support");
  return (
    <fieldset className="support-related" disabled={disabled}>
      <legend>{t("related")}</legend>
      <p className="muted">{t("relatedHint")}</p>
      {relatedFields.map(([key, label, directory]) => {
        const options = context[directory];
        const selected = values[key];
        return (
          <Field key={key} id={`support-${key}`} label={t(label)}>
            <select
              value={selected}
              onChange={(event) => onChange(key, event.target.value)}
            >
              <option value="">—</option>
              {selected && !options.some(({ id }) => id === selected) && (
                <option value={selected}>{t("relatedValueUnavailable")}</option>
              )}
              {options.map((option) => (
                <option key={option.id} value={option.id}>
                  {option.label}
                </option>
              ))}
            </select>
          </Field>
        );
      })}
    </fieldset>
  );
}

/** Create a private ticket from reviewed input and retain the same retry identity across uncertain transport results. */
function NewTicket({
  actor,
  onClose,
  onCreated,
}: {
  actor: string;
  onClose: () => void;
  onCreated: (id: string) => void;
}) {
  const { t } = useTranslation("support");
  const online = useOnline();
  const options = useQuery(supportContextQuery(actor));
  const context = options.data;
  const [values, setValues] = useState({
    title: "",
    description: "",
    category: "general" as (typeof supportCategories)[number],
    course_run_id: "",
    claim_id: "",
    organisation_id: "",
  });
  const retry = useRequestKey();
  const [invalid, setInvalid] = useState(false);
  const create = useMutation({
    mutationFn: async () => {
      requireOnline();
      const parsed = newTicketSchema.safeParse(values);
      if (!parsed.success) {
        setInvalid(true);
        throw Error("invalid");
      }
      const signature = JSON.stringify(parsed.data);
      const retryId = retry.forInput(signature);
      return createTicket(parsed.data, retryId);
    },
  });
  const canSubmit =
    online &&
    options.isSuccess &&
    !create.isPending &&
    values.title.trim() &&
    values.description.trim();
  const form = (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        // Only navigate while this form is still mounted.
        if (canSubmit) create.mutate(undefined, { onSuccess: onCreated });
      }}
    >
      <Field
        id="support-title"
        label={t("titleLabel")}
        error={invalid && !values.title.trim()}
      >
        <input
          required
          maxLength={200}
          value={values.title}
          disabled={create.isPending}
          onChange={(event) =>
            setValues({ ...values, title: event.target.value })
          }
        />
      </Field>
      <Field id="support-category" label={t("category")}>
        <select
          value={values.category}
          disabled={create.isPending}
          onChange={(event) =>
            setValues({
              ...values,
              category: event.target.value as typeof values.category,
            })
          }
        >
          {supportCategories.map((category) => (
            <option key={category} value={category}>
              {t(category)}
            </option>
          ))}
        </select>
      </Field>
      <Field
        id="support-description"
        label={t("descriptionLabel")}
        error={invalid && !values.description.trim()}
      >
        <textarea
          required
          rows={6}
          maxLength={12000}
          value={values.description}
          disabled={create.isPending}
          onChange={(event) =>
            setValues({ ...values, description: event.target.value })
          }
        />
      </Field>
      {context &&
        Boolean(
          context.courses.length ||
          context.claims.length ||
          context.organisations.length,
        ) && (
          <details className="support-related-disclosure">
            <summary>{t("related")}</summary>
            <RelatedFields
              context={context}
              values={values}
              disabled={create.isPending}
              onChange={(key, value) => setValues({ ...values, [key]: value })}
            />
          </details>
        )}
      <Button disabled={!canSubmit}>
        {t(create.isPending ? "creating" : "create")}
      </Button>
      {create.isError && (
        <Notice kind="error">{t(supportError(create.error))}</Notice>
      )}
    </form>
  );
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      title={t("new")}
      description={t("privacy")}
      closeDisabled={create.isPending}
    >
      {options.isError ? (
        <ErrorState retry={() => void options.refetch()} />
      ) : options.isPending ? (
        <Loading />
      ) : (
        form
      )}
    </Dialog>
  );
}

/** Page and search the current ownership/capability projection without fetching unrelated ticket bodies. */
function TicketList({
  actor,
  context,
  staff,
}: {
  actor: string;
} & (
  { staff: false; context?: never } | { staff: true; context: SupportContext }
)) {
  const { t, i18n } = useTranslation("support");
  const online = useOnline();
  const navigate = useNavigate();
  const [params, setParams] = useSearchParams();
  const statuses = staff
    ? ([
        "active",
        "waiting_for_user",
        "finished",
        ...supportStatuses.filter((value) => value !== "waiting_for_user"),
      ] as const)
    : supportStatuses;
  const defaultStatus = staff ? "active" : "";
  const initialStatus = params.get("status") ?? defaultStatus;
  const filter = {
    search: params.get("q")?.slice(0, 200) ?? "",
    status:
      initialStatus === "" || statuses.some((value) => value === initialStatus)
        ? initialStatus
        : defaultStatus,
  };
  const [appliedFilter, setAppliedFilter] = useState(filter);
  const [search, setSearch] = useState(filter.search);
  const [filtersOpen, setFiltersOpen] = useState(false);
  const [pages, setPages] = useState<{ at: string; id: string }[]>([]);
  const searchChanged = filter.search !== appliedFilter.search;
  const filterChanged = searchChanged || filter.status !== appliedFilter.status;
  if (filterChanged) {
    setAppliedFilter(filter);
    setPages([]);
    if (searchChanged) setSearch(filter.search);
  }
  const cursor = filterChanged ? null : (pages.at(-1) ?? null);
  const searchField = useRef<HTMLInputElement>(null);
  const creating = !staff && params.get("new") === "1";
  const basePath = staff ? supportInboxPath : ownTicketsPath;
  const tickets = useQuery(
    supportTicketsQuery(
      actor,
      staff ? "staff" : "own",
      filter.search,
      filter.status,
      cursor,
    ),
  );
  const inStaffQueue =
    staff && staffQueues.some(({ status }) => status === filter.status);
  const activeFilters =
    Number(Boolean(filter.search)) +
    Number(filter.status !== "" && !inStaffQueue);
  const detailParams = new URLSearchParams(params);
  detailParams.delete("new");

  /** Link to a ticket with the originating list filters available for the return action. */
  function ticketPath(id: string) {
    const search = detailParams.toString();
    return { pathname: `${basePath}/${id}`, search };
  }

  /** Keep applied filters in the list location and reset pagination when they change. */
  function applyFilters(search: string, status: string) {
    const next = new URLSearchParams(params);
    if (search) next.set("q", search);
    else next.delete("q");
    if (status === defaultStatus) next.delete("status");
    else next.set("status", status);
    setPages([]);
    setParams(next, { replace: true });
  }

  function resetFilters() {
    setSearch("");
    applyFilters("", defaultStatus);
    if (filtersOpen) searchField.current?.focus();
    else setFiltersOpen(true);
  }

  /** Opening the new-ticket dialog through Help or the list uses the same draft. */
  function setCreating(open: boolean) {
    const next = new URLSearchParams(params);
    if (open) next.set("new", "1");
    else next.delete("new");
    setParams(next, { replace: true });
  }

  return (
    <>
      <PageHeading
        tone="mint"
        title={t(staff ? "staffTitle" : "title")}
        description={t(staff ? "staffDescription" : "description")}
        action={
          !staff && (
            <Button onClick={() => setCreating(true)} disabled={!online}>
              {t("new")}
            </Button>
          )
        }
      />
      {staff && (
        <div
          className="section-navigation support-queues"
          role="group"
          aria-label={t("queues")}
        >
          {staffQueues.map(({ status, label, tone }) => (
            <button
              key={status}
              type="button"
              className="tone-card"
              data-tone={tone}
              aria-pressed={filter.status === status}
              disabled={!online}
              onClick={() => applyFilters(filter.search, status)}
            >
              <strong>{t(label)}</strong>
            </button>
          ))}
        </div>
      )}
      <div className="result-tools support-list-tools">
        {filter.search && (
          <p className="result-filter-context support-applied-search">
            {t("resultsFor", { term: filter.search })}
          </p>
        )}
        <ResultFilter
          label={t("filterOptions")}
          activeCount={activeFilters}
          open={filtersOpen}
          onOpenChange={setFiltersOpen}
          onExpand={() => searchField.current?.focus()}
        >
          <form
            className="support-filters"
            role="search"
            aria-label={t("search")}
            onSubmit={(event) => {
              event.preventDefault();
              const term = search.trim();
              if (!cursor && filter.search === term) void tickets.refetch();
              applyFilters(term, filter.status);
            }}
          >
            <Field id="support-search" label={t("search")}>
              <input
                ref={searchField}
                type="search"
                value={search}
                maxLength={200}
                onChange={(event) => setSearch(event.target.value)}
              />
            </Field>
            <Field id="support-filter-status" label={t("status")}>
              <select
                value={filter.status}
                disabled={!online}
                onChange={(event) =>
                  applyFilters(filter.search, event.target.value)
                }
              >
                <option value="">{t("all")}</option>
                {statuses.map((value) => (
                  <option key={value} value={value}>
                    {t(
                      value === "active"
                        ? "staffActive"
                        : value === "finished"
                          ? "staffFinished"
                          : value,
                    )}
                  </option>
                ))}
              </select>
            </Field>
            <Button
              type="submit"
              variant="secondary"
              disabled={!online || tickets.isFetching}
            >
              {t("filter")}
            </Button>
          </form>
        </ResultFilter>
      </div>
      {tickets.isError ? (
        <ErrorState retry={() => void tickets.refetch()} />
      ) : tickets.isPending ? (
        <Loading />
      ) : (
        <>
          <ul className="support-ticket-list">
            {tickets.data.items.map((ticket) => (
              <li
                key={ticket.id}
                className="panel support-ticket-card"
                data-tone={ticketTones[ticket.status]}
              >
                <div className="support-ticket-summary">
                  <div className="support-labels">
                    <span className="badge support-status">
                      {t(ticket.status)}
                    </span>
                    <span className="badge">{t(ticket.category)}</span>
                  </div>
                  <h2>
                    <Link to={ticketPath(ticket.id)}>{ticket.title}</Link>
                  </h2>
                  <p className="muted">
                    {staff && (
                      <>
                        {t("requester")}: {ticket.requester_name}
                        {ticket.mine && ` · ${t("mine")}`}
                        {" · "}
                      </>
                    )}
                    {t("updated")}{" "}
                    <time dateTime={ticket.updated_at}>
                      {dateTime(ticket.updated_at, i18n.language, "UTC")} · UTC
                    </time>
                  </p>
                </div>
                <dl>
                  <dt>{t("priority")}</dt>
                  <dd>
                    <span
                      className="support-priority"
                      data-priority={ticket.priority}
                    >
                      {t(ticket.priority)}
                    </span>
                  </dd>
                  <dt>{t("assigned")}</dt>
                  <dd>{ticket.assigned_name || t("unassigned")}</dd>
                </dl>
              </li>
            ))}
          </ul>
          {!tickets.data.items.length && (
            <div className="panel support-empty">
              <p role="status">
                {t(
                  cursor
                    ? "emptyPage"
                    : activeFilters > 0
                      ? "empty"
                      : filter.status === "active"
                        ? "emptyStaff"
                        : inStaffQueue && filter.status !== ""
                          ? "emptyQueue"
                          : "emptyInbox",
                )}
              </p>
              {activeFilters > 0 && (
                <Button
                  type="button"
                  variant="secondary"
                  onClick={resetFilters}
                >
                  {t("clearFilters")}
                </Button>
              )}
            </div>
          )}
          {(cursor || tickets.data.has_more) && (
            <div className="support-actions">
              <Button
                variant="secondary"
                disabled={!cursor || tickets.isFetching || !online}
                onClick={() => setPages((previous) => previous.slice(0, -1))}
              >
                {t("newer")}
              </Button>
              <Button
                variant="secondary"
                disabled={
                  !tickets.data.next_cursor ||
                  !tickets.data.has_more ||
                  tickets.isFetching ||
                  !online
                }
                onClick={() => {
                  const next = tickets.data.next_cursor;
                  if (next) setPages([...pages, next]);
                }}
              >
                {t("older")}
              </Button>
            </div>
          )}
        </>
      )}
      {staff && (
        <details className="panel support-report">
          <summary>{t("report")}</summary>
          <p className="muted">{t("reportHint")}</p>
          {context.report.length ? (
            <div className="support-report-grid">
              {context.report.map((item) => (
                <article key={item.category}>
                  <h3>{t(item.category)}</h3>
                  <dl>
                    <dt>{t("outstanding")}</dt>
                    <dd>{item.outstanding}</dd>
                    <dt>{t("total")}</dt>
                    <dd>{item.total}</dd>
                    <dt>{t("resolution")}</dt>
                    <dd>
                      {item.resolution_hours === null
                        ? "—"
                        : new Intl.NumberFormat(i18n.language, {
                            maximumFractionDigits: 2,
                          }).format(item.resolution_hours)}
                    </dd>
                  </dl>
                </article>
              ))}
            </div>
          ) : (
            <p>{t("noReport")}</p>
          )}
        </details>
      )}
      {creating && (
        <NewTicket
          actor={actor}
          onClose={() => setCreating(false)}
          onCreated={(id) => {
            navigate(ticketPath(id), { replace: true });
          }}
        />
      )}
    </>
  );
}

/** Bind replies, decisions and internal notes to the reviewed ticket version and current support authority. */
function TicketActionForm({
  actor,
  ticket,
  confirmed,
  context,
  action,
  title,
  refreshing,
  reload,
  refresh,
  onClose,
}: {
  actor: string;
  ticket: SupportTicket;
  confirmed: SupportTicket;
  context: SupportContext | undefined;
  action: SupportAction;
  title: string;
  refreshing: boolean;
  reload: () => Promise<number | null>;
  refresh: () => Promise<void>;
  onClose: () => void;
}) {
  const { t } = useTranslation("support");
  const online = useOnline();
  const [reviewed, setReviewed] = useState(ticket);
  const [reloadedVersion, setReloadedVersion] = useState<number | null>(null);
  const [body, setBody] = useState("");
  const [reason, setReason] = useState("");
  const [status, setStatus] = useState<string>(
    supportNextStatuses(ticket.status)[0] ?? "",
  );
  const [assignee, setAssignee] = useState(ticket.assigned_to ?? "");
  const [priority, setPriority] = useState<string>(ticket.priority);
  const [links, setLinks] = useState(() => ticketLinks(ticket));
  const retry = useRequestKey();
  const messageAction = action === "reply" || action === "internal_note";
  const statusAction = action === "status" || action === "reopen";
  const reviewedLinks = ticketLinks(reviewed);
  const latestLinks = ticketLinks(confirmed);
  // The ticket read may redact an unrelated association. Send only fields
  // changed by this editor and distinguish a deliberate removal from omission.
  const linkChanges: Partial<Record<keyof RelatedLinks, string | null>> = {};
  if (action === "links") {
    for (const [key] of relatedFields) {
      if (links[key] !== reviewedLinks[key])
        linkChanges[key] = links[key] || null;
    }
  }
  const update = useMutation({
    mutationFn: async () => {
      requireOnline();
      const payload = messageAction
        ? { body }
        : statusAction
          ? { status, reason }
          : action === "assign"
            ? { user_id: assignee }
            : action === "priority"
              ? { priority }
              : { partial: true, ...linkChanges };
      const retryId = retry.forInput(
        JSON.stringify([reviewed.version, payload]),
      );
      return updateTicket(
        ticket.id,
        action,
        payload,
        reviewed.version,
        retryId,
      );
    },
    onSuccess: refresh,
  });
  // A background refresh or a rejected stale write must never silently rebase
  // a reply, status change, assignment or internal note to a newer version.
  const error = update.isError ? supportError(update.error) : null;
  const needsReview =
    confirmed.version !== reviewed.version || error === "conflict";
  const showConfirmed =
    confirmed.version !== reviewed.version ||
    reloadedVersion === confirmed.version;
  const linksConflict =
    action === "links" &&
    relatedFields.some(
      ([key]) =>
        links[key] !== reviewedLinks[key] &&
        latestLinks[key] !== reviewedLinks[key] &&
        latestLinks[key] !== links[key],
    );
  const nextStatuses = supportNextStatuses(reviewed.status);
  const latestMessage = confirmed.messages.at(-1);
  const actionAvailable =
    action === "reopen"
      ? confirmed.can_reopen
      : (action === "reply" || confirmed.can_manage) &&
        (!messageAction || acceptsReplies(confirmed.status)) &&
        (action !== "status" ||
          supportNextStatuses(confirmed.status).length > 0);
  const canSubmit =
    online &&
    !update.isPending &&
    !needsReview &&
    actionAvailable &&
    (!messageAction || body.trim()) &&
    (!statusAction || reason.trim()) &&
    (action !== "status" || nextStatuses.some((value) => value === status)) &&
    (action !== "assign" || assignee !== (reviewed.assigned_to ?? "")) &&
    (action !== "links" || Object.keys(linkChanges).length > 0);
  const form = (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        if (canSubmit) update.mutate(undefined, { onSuccess: onClose });
      }}
    >
      {messageAction && (
        <>
          <Field id="support-message" label={t("body")}>
            <textarea
              required
              rows={6}
              maxLength={12000}
              disabled={update.isPending}
              value={body}
              onChange={(event) => setBody(event.target.value)}
            />
          </Field>
        </>
      )}
      {action === "status" && (
        <Field id="support-status" label={t("status")}>
          <select
            disabled={update.isPending}
            value={status}
            onChange={(event) => setStatus(event.target.value)}
          >
            {!status && <option value="">{t("chooseStatus")}</option>}
            {nextStatuses.map((value) => (
              <option key={value} value={value}>
                {t(value)}
              </option>
            ))}
          </select>
        </Field>
      )}
      {statusAction && (
        <Field
          id="support-reason"
          label={t("reason")}
          hint={action === "reopen" ? t("reopenHint") : undefined}
        >
          <textarea
            required
            rows={4}
            maxLength={2000}
            disabled={update.isPending}
            value={reason}
            onChange={(event) => setReason(event.target.value)}
          />
        </Field>
      )}
      {action === "assign" && context && (
        <>
          <Field id="support-assignee" label={t("assigned")}>
            <select
              disabled={update.isPending}
              value={assignee}
              onChange={(event) => setAssignee(event.target.value)}
            >
              <option value="">{t("unassigned")}</option>
              {context.staff.map((staff) => (
                <option key={staff.id} value={staff.id}>
                  {staff.name}
                </option>
              ))}
            </select>
          </Field>
          {context.staff.some((person) => person.id === actor) &&
            assignee !== actor && (
              <Button
                type="button"
                variant="secondary"
                disabled={update.isPending}
                onClick={() => setAssignee(actor)}
              >
                {t("assignMe")}
              </Button>
            )}
        </>
      )}
      {action === "priority" && (
        <Field id="support-priority" label={t("priority")}>
          <select
            disabled={update.isPending}
            value={priority}
            onChange={(event) => setPriority(event.target.value)}
          >
            {["low", "normal", "high", "urgent"].map((value) => (
              <option key={value} value={value}>
                {t(value)}
              </option>
            ))}
          </select>
        </Field>
      )}
      {action === "links" && context && (
        <RelatedFields
          context={context}
          values={links}
          disabled={update.isPending}
          onChange={(key, value) => setLinks({ ...links, [key]: value })}
        />
      )}
      {needsReview && !update.isPending && (
        <div className="support-review">
          <Notice kind="error">
            {t(showConfirmed ? "reviewChanged" : "conflict")}
          </Notice>
          {showConfirmed ? (
            <>
              <dl className="support-facts">
                <div>
                  <dt>{t("status")}</dt>
                  <dd>{t(confirmed.status)}</dd>
                </div>
                <div>
                  <dt>{t("assigned")}</dt>
                  <dd>{confirmed.assigned_name || t("unassigned")}</dd>
                </div>
                <div>
                  <dt>{t("priority")}</dt>
                  <dd>{t(confirmed.priority)}</dd>
                </div>
              </dl>
              {action === "links" && context && (
                <div role="group" aria-label={t("currentRelated")}>
                  <p>{t("currentRelated")}</p>
                  <dl className="support-facts">
                    {relatedFields.map(([key, label, directory]) => {
                      const value = latestLinks[key];
                      const option = context[directory].find(
                        ({ id }) => id === value,
                      );
                      return (
                        <div key={key}>
                          <dt>{t(label)}</dt>
                          <dd>
                            {value
                              ? (option?.label ?? t("relatedValueUnavailable"))
                              : "—"}
                          </dd>
                        </div>
                      );
                    })}
                  </dl>
                </div>
              )}
              {messageAction && latestMessage && (
                <p className="support-review-message">
                  <strong>
                    {t(latestMessage.internal ? "internal" : "latestReply")} ·{" "}
                    {latestMessage.author_name}
                  </strong>
                  <span>
                    {latestMessage.body.slice(0, 240)}
                    {latestMessage.body.length > 240 && "…"}
                  </span>
                </p>
              )}
              {actionAvailable ? (
                <Button
                  type="button"
                  variant="secondary"
                  disabled={!online || refreshing}
                  onClick={() => {
                    if (action === "links") {
                      // Keep the draft in sync with what Save will change.
                      // Untouched fields display their latest recorded values.
                      const rebased = { ...latestLinks };
                      for (const [key] of relatedFields) {
                        if (links[key] !== reviewedLinks[key])
                          rebased[key] = links[key];
                      }
                      setLinks(rebased);
                    }
                    setReviewed(confirmed);
                    setReloadedVersion(null);
                    update.reset();
                    if (
                      action === "status" &&
                      !supportNextStatuses(confirmed.status).some(
                        (value) => value === status,
                      )
                    )
                      setStatus("");
                  }}
                >
                  {t(
                    linksConflict ? "confirmRelatedConflict" : "confirmReview",
                  )}
                </Button>
              ) : (
                <p>{t("actionUnavailable")}</p>
              )}
            </>
          ) : (
            <Button
              type="button"
              variant="secondary"
              disabled={!online || refreshing}
              onClick={async () => setReloadedVersion(await reload())}
            >
              {t("refresh")}
            </Button>
          )}
        </div>
      )}
      {error && error !== "conflict" && (
        <Notice kind="error">{t(error)}</Notice>
      )}
      <div className="support-action-submit">
        <Button disabled={!canSubmit}>
          {t(
            action === "internal_note"
              ? "note"
              : action === "reply"
                ? "send"
                : "save",
          )}
        </Button>
      </div>
    </form>
  );
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      title={title}
      description={t(
        action === "internal_note"
          ? "internalHint"
          : action === "reply"
            ? "replyHint"
            : "changeHint",
      )}
      closeDisabled={update.isPending}
    >
      {form}
    </Dialog>
  );
}

/** Use the existing quarantine/scan gateway before dedicating a clean version to this ticket; attachment ACLs remain server-side. */
function SupportUpload({
  actor,
  ticket,
  refreshing,
  refresh,
}: {
  actor: string;
  ticket: SupportTicket;
  refreshing: boolean;
  refresh: () => Promise<void>;
}) {
  const { t } = useTranslation("support");
  const online = useOnline();
  const input = useRef<HTMLInputElement>(null);
  const chooseFile = useRef<HTMLButtonElement>(null);
  const [internal, setInternal] = useState(false);
  const [file, setFile] = useState<File | null>(null);
  const [progress, setProgress] = useState(0);
  const transferId = useRef<string | null>(null);
  const [documentId, setDocumentId] = useState<string | null>(null);
  const attachRequest = useRequestKey();
  function resetSelection(next: File | null) {
    transferId.current = null;
    attachRequest.clear();
    setDocumentId(null);
    setFile(next);
    setProgress(0);
  }
  const upload = useMutation({
    mutationFn: async (file: File) => {
      requireOnline();
      // The scan is independent of the ticket revision and attachment audience.
      // Reuse the same upload on retry, but bind linking to the reviewed version.
      transferId.current ??= crypto.randomUUID();
      const cleanDocument =
        documentId ??
        (
          await uploadDocument(
            file,
            {
              scope: "personal",
              kind: "material",
              clientId: transferId.current,
              expectedActor: actor,
            },
            setProgress,
          )
        ).id;
      setDocumentId(cleanDocument);
      // A previous request may have committed after the connection was lost.
      if (
        ticket.attachments.some(
          (attachment) => attachment.document_id === cleanDocument,
        )
      )
        return;
      await updateTicket(
        ticket.id,
        "attach",
        { document_id: cleanDocument, internal },
        ticket.version,
        attachRequest.forInput(
          JSON.stringify([cleanDocument, internal, ticket.version]),
        ),
      );
    },
    onSuccess: async () => {
      resetSelection(null);
      await refresh();
    },
  });
  const error = supportError(upload.error);
  return (
    <div className="support-upload">
      <p className="muted">{t("attachmentHint")}</p>
      {ticket.can_manage && (
        <label className="checkbox-label">
          <input
            type="checkbox"
            checked={internal}
            disabled={upload.isPending}
            onChange={(event) => setInternal(event.target.checked)}
          />
          {t("internalOnly")}
        </label>
      )}
      <input
        ref={input}
        type="file"
        hidden
        accept={acceptedFiles}
        aria-label={t("chooseAttachment")}
        disabled={!online || upload.isPending}
        onChange={(event) => {
          const file = event.target.files?.[0];
          event.target.value = "";
          if (file) {
            upload.reset();
            resetSelection(file);
          }
        }}
      />
      <Button
        variant="secondary"
        type="button"
        disabled={!online || upload.isPending}
        ref={chooseFile}
        onClick={() => input.current?.click()}
      >
        <Upload size={18} aria-hidden="true" />
        {t("chooseAttachment")}
      </Button>
      {file && (
        <div className="support-selection">
          <p>
            <strong>{file.name}</strong>
          </p>
          <p>{t(internal ? "internalAttachment" : "sharedAttachment")}</p>
          <div className="support-actions">
            <Button
              disabled={!online || upload.isPending || refreshing}
              onClick={() => upload.mutate(file)}
            >
              {t(documentId ? "linkAttachment" : "attachment")}
            </Button>
            <Button
              variant="ghost"
              disabled={upload.isPending}
              onClick={() => {
                upload.reset();
                resetSelection(null);
                chooseFile.current?.focus();
              }}
            >
              {t("removeAttachment")}
            </Button>
          </div>
        </div>
      )}
      {upload.isPending && (
        <p role="status">
          {t("uploadPending")} {Math.round(progress)}%
        </p>
      )}
      {upload.isError && (
        <>
          <Notice kind="error">
            {t(error === "error" ? "fileFailed" : error)}
          </Notice>
          {error === "conflict" && (
            <Button
              type="button"
              variant="secondary"
              disabled={!online || refreshing}
              onClick={() => void refresh()}
            >
              {t("refresh")}
            </Button>
          )}
        </>
      )}
    </div>
  );
}

/** Permanently delete a ticket after explicit confirmation, a >= 5 char reason, and version verification. */
function DeleteTicketDialog({
  ticket,
  confirmed,
  refreshing,
  reload,
  onClose,
  onDeleted,
}: {
  ticket: SupportTicket;
  confirmed: SupportTicket;
  refreshing: boolean;
  reload: () => Promise<number | null>;
  onClose: () => void;
  onDeleted: () => Promise<void>;
}) {
  const { t } = useTranslation("support");
  const online = useOnline();
  const [reviewedVersion, setReviewedVersion] = useState(ticket.version);
  const [reloadedVersion, setReloadedVersion] = useState<number | null>(null);
  const [reason, setReason] = useState("");
  const [invalid, setInvalid] = useState(false);
  const retry = useRequestKey();
  const remove = useMutation({
    mutationFn: async (trimmedReason: string) => {
      requireOnline();
      const retryId = retry.forInput(
        JSON.stringify(["delete", reviewedVersion, trimmedReason]),
      );
      return updateTicket(
        ticket.id,
        "delete",
        { reason: trimmedReason },
        reviewedVersion,
        retryId,
      );
    },
    onSuccess: async () => {
      await onDeleted();
    },
  });
  const error = remove.isError ? supportError(remove.error) : null;
  const needsReview =
    confirmed.version !== reviewedVersion || error === "conflict";
  const showConfirmed =
    confirmed.version !== reviewedVersion ||
    reloadedVersion === confirmed.version;
  const canSubmit = online && !remove.isPending && !needsReview;
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      title={t("deleteConfirmTitle")}
      description={t("deleteConfirmHint")}
      closeDisabled={remove.isPending}
    >
      <form
        noValidate
        onSubmit={(event) => {
          event.preventDefault();
          if (!canSubmit) return;
          const trimmed = reason.trim();
          if (trimmed.length < 5) {
            setInvalid(true);
            return;
          }
          setInvalid(false);
          remove.mutate(trimmed);
        }}
      >
        <Field
          id="support-delete-reason"
          label={t("reason")}
          hint={t("deleteReasonHint")}
          error={invalid}
        >
          <textarea
            required
            rows={4}
            maxLength={2000}
            disabled={remove.isPending}
            value={reason}
            onChange={(event) => {
              setReason(event.target.value);
              if (invalid && event.target.value.trim().length >= 5)
                setInvalid(false);
            }}
          />
        </Field>
        {invalid && <Notice kind="error">{t("deleteReasonInvalid")}</Notice>}
        {needsReview && !remove.isPending && (
          <div className="support-review">
            <Notice kind="error">
              {t(showConfirmed ? "reviewChanged" : "conflict")}
            </Notice>
            {showConfirmed ? (
              <Button
                type="button"
                variant="secondary"
                disabled={!online || refreshing}
                onClick={() => {
                  setReviewedVersion(confirmed.version);
                  setReloadedVersion(null);
                  remove.reset();
                }}
              >
                {t("confirmReview")}
              </Button>
            ) : (
              <Button
                type="button"
                variant="secondary"
                disabled={!online || refreshing}
                onClick={async () => setReloadedVersion(await reload())}
              >
                {t("refresh")}
              </Button>
            )}
          </div>
        )}
        {error && error !== "conflict" && (
          <Notice kind="error">{t(error)}</Notice>
        )}
        <div className="support-actions support-action-submit">
          <Button variant="danger" disabled={!canSubmit}>
            {t(remove.isPending ? "deleting" : "deleteConfirm")}
          </Button>
          <Button
            type="button"
            variant="secondary"
            disabled={remove.isPending}
            onClick={onClose}
          >
            {t("cancel")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

/** Render only current permitted messages, notes and files; hide retained staff-only content after a capability-denied refresh. */
function TicketDetail({
  actor,
  id,
  staff,
}: {
  actor: string;
  id: string;
  staff: boolean;
}) {
  const { t, i18n } = useTranslation("support");
  const online = useOnline();
  const cache = useQueryClient();
  const navigate = useNavigate();
  const { search } = useLocation();
  const back = { pathname: staff ? supportInboxPath : ownTicketsPath, search };
  const ticket = useQuery(supportTicketQuery(actor, id));
  // The ticket read already authorizes ordinary requester access. Only the
  // staff projection requires the option directory and its capability check.
  const requiresContext = staff || ticket.data?.can_manage === true;
  const context = useQuery({
    ...supportContextQuery(actor),
    enabled: requiresContext,
  });
  const [editing, setEditing] = useState<{
    action: SupportAction;
    ticket: SupportTicket;
  } | null>(null);
  const [deleting, setDeleting] = useState<SupportTicket | null>(null);
  const [downloadFailed, setDownloadFailed] = useState(false);
  const [downloading, setDownloading] = useState<string | null>(null);
  const refresh = async () => {
    await Promise.all([
      cache.invalidateQueries({ queryKey: ["support-ticket", actor, id] }),
      cache.invalidateQueries({ queryKey: ["support-tickets", actor] }),
      cache.invalidateQueries({ queryKey: ["support-context", actor] }),
      cache.invalidateQueries({ queryKey: ["notifications", actor] }),
    ]);
  };
  if (requiresContext && context.isError)
    return <ErrorState retry={() => void context.refetch()} />;
  if (staff && context.isSuccess && !context.data.can_manage)
    return <Notice kind="error">{t("denied")}</Notice>;
  if (ticket.isError)
    return (
      <>
        <Link to={back}>{t(staff ? "staffTitle" : "title")}</Link>
        <Notice kind="error">{t(supportError(ticket.error))}</Notice>
        <Button
          disabled={!online || ticket.isFetching}
          onClick={() => void refresh()}
        >
          {t("refresh")}
        </Button>
      </>
    );
  if (ticket.isPending || (requiresContext && context.isPending))
    return <Loading />;
  const row = ticket.data;
  // A newly observed capability loss must immediately redact any retained
  // staff projection while the detailed query revalidates its own permission.
  if (row.can_manage && !context.data?.can_manage)
    return <Notice kind="error">{t("denied")}</Notice>;
  // Notifications and older links still use /support/:id. Move a permitted
  // foreign ticket to the staff inbox while keeping the original URL valid.
  if (!row.mine && !staff && row.can_manage)
    return (
      <Navigate
        to={{ pathname: `${supportInboxPath}/${id}`, search }}
        replace
      />
    );
  const title = (action: SupportAction) =>
    action === "status"
      ? "changeStatus"
      : action === "internal_note"
        ? "internal"
        : action === "assign"
          ? "assignTicket"
          : action === "priority"
            ? "changePriority"
            : action === "reply"
              ? "writeReply"
              : action === "links"
                ? "related"
                : action;
  return (
    <div className="support-ticket-detail">
      <Link className="text-link support-back" to={back}>
        {t(staff ? "staffTitle" : "title")}
      </Link>
      <PageHeading
        tone="mint"
        title={row.title}
        description={`${t(row.category)} · ${t(row.status)}`}
        action={
          <Button
            variant="secondary"
            disabled={!online || ticket.isFetching}
            onClick={() => void refresh()}
          >
            {t("refresh")}
          </Button>
        }
      />
      <section
        className="panel support-overview"
        data-tone={ticketTones[row.status]}
      >
        <LifeBuoy size={28} aria-hidden="true" />
        <div>
          <p className="preserve-text">{row.description}</p>
          <dl className="support-facts">
            <div>
              <dt>{t("requester")}</dt>
              <dd>{row.requester_name}</dd>
            </div>
            <div>
              <dt>{t("assigned")}</dt>
              <dd>{row.assigned_name || t("unassigned")}</dd>
            </div>
            <div>
              <dt>{t("priority")}</dt>
              <dd>
                <span className="support-priority" data-priority={row.priority}>
                  {t(row.priority)}
                </span>
              </dd>
            </div>
          </dl>
          {(row.can_manage || row.can_reopen) && (
            <div className="support-actions">
              {row.can_manage &&
                (["status", "assign", "priority", "links"] as const)
                  .filter(
                    (action) =>
                      action !== "status" ||
                      supportNextStatuses(row.status).length,
                  )
                  .map((action) => (
                    <Button
                      key={action}
                      variant="secondary"
                      disabled={!online}
                      onClick={() => setEditing({ action, ticket: row })}
                    >
                      {t(title(action))}
                    </Button>
                  ))}
              {row.can_reopen && (
                <Button
                  variant="secondary"
                  disabled={!online}
                  onClick={() => setEditing({ action: "reopen", ticket: row })}
                >
                  {t("reopen")}
                </Button>
              )}
              {row.can_manage && (
                <Button
                  variant="danger"
                  disabled={!online}
                  onClick={() => setDeleting(row)}
                >
                  {t("deleteTicket")}
                </Button>
              )}
            </div>
          )}
        </div>
      </section>
      <section className="panel">
        <div className="section-heading">
          <h2>{t("conversation")}</h2>
          {acceptsReplies(row.status) && (
            <div className="support-actions">
              <Button
                disabled={!online}
                onClick={() => setEditing({ action: "reply", ticket: row })}
              >
                <MessageSquare size={18} aria-hidden="true" />
                {t("writeReply")}
              </Button>
              {row.can_manage && (
                <Button
                  variant="secondary"
                  disabled={!online}
                  onClick={() =>
                    setEditing({ action: "internal_note", ticket: row })
                  }
                >
                  {t("writeNote")}
                </Button>
              )}
            </div>
          )}
        </div>
        {row.messages.length ? (
          <ol className="support-thread">
            {row.messages.map((message) => (
              <li
                key={message.id}
                className={message.internal ? "support-internal" : ""}
              >
                <div>
                  <strong>{message.author_name}</strong>{" "}
                  <time dateTime={message.created_at}>
                    {dateTime(message.created_at, i18n.language, "UTC")} · UTC
                  </time>
                </div>
                {message.internal && (
                  <span className="badge">{t("internal")}</span>
                )}
                <p className="preserve-text">{message.body}</p>
              </li>
            ))}
          </ol>
        ) : (
          <p className="muted">{t("noReplies")}</p>
        )}
      </section>
      <section className="panel">
        <h2>{t("attachments")}</h2>
        <ul className="support-files">
          {row.attachments.map((file) => (
            <li key={file.id}>
              <span>
                {file.name}{" "}
                {file.internal && (
                  <span className="badge">{t("internal")}</span>
                )}
              </span>
              <Button
                variant="ghost"
                disabled={!online || downloading !== null}
                aria-label={`${t("download")}: ${file.name}`}
                onClick={async () => {
                  setDownloadFailed(false);
                  setDownloading(file.id);
                  try {
                    await saveDownload(
                      file.document_id,
                      file.name,
                      file.version_id,
                    );
                  } catch {
                    setDownloadFailed(true);
                  } finally {
                    setDownloading(null);
                  }
                }}
              >
                {t("download")}
              </Button>
            </li>
          ))}
        </ul>
        {downloadFailed && <Notice kind="error">{t("fileFailed")}</Notice>}
        {acceptsReplies(row.status) && (
          <SupportUpload
            key={`${actor}:${id}:${row.can_manage}`}
            actor={actor}
            ticket={row}
            refreshing={ticket.isFetching}
            refresh={refresh}
          />
        )}
      </section>
      <section className="panel">
        <h2>{t("history")}</h2>
        <ol className="support-history">
          {row.events.map((event) => (
            <li key={event.id}>
              <strong>
                {t(
                  event.action === "status"
                    ? "statusChanged"
                    : event.action === "priority"
                      ? "priorityChanged"
                      : event.action === "reopen"
                        ? "reopened"
                        : event.action,
                )}
              </strong>
              <span>
                {event.actor_name} ·{" "}
                {dateTime(event.created_at, i18n.language, "UTC")} · UTC
              </span>
              {event.new_status && (
                <p>
                  {t(event.previous_status ?? "open")} → {t(event.new_status)}
                </p>
              )}
              {event.reason && <p className="preserve-text">{event.reason}</p>}
            </li>
          ))}
        </ol>
      </section>
      {editing && (
        <TicketActionForm
          key={`${editing.action}:${editing.ticket.version}`}
          actor={actor}
          ticket={editing.ticket}
          confirmed={row}
          context={context.data}
          action={editing.action}
          title={t(title(editing.action))}
          refreshing={ticket.isFetching}
          reload={async () => {
            const result = await ticket.refetch();
            return result.isSuccess ? result.data.version : null;
          }}
          refresh={refresh}
          onClose={() => setEditing(null)}
        />
      )}
      {deleting && (
        <DeleteTicketDialog
          ticket={deleting}
          confirmed={row}
          refreshing={ticket.isFetching}
          reload={async () => {
            const result = await ticket.refetch();
            return result.isSuccess ? result.data.version : null;
          }}
          onClose={() => setDeleting(null)}
          onDeleted={async () => {
            setDeleting(null);
            await Promise.all([
              cache.removeQueries({
                queryKey: ["support-ticket", actor, id],
              }),
              cache.invalidateQueries({ queryKey: ["support-tickets", actor] }),
              cache.invalidateQueries({ queryKey: ["support-context", actor] }),
              cache.invalidateQueries({ queryKey: ["notifications", actor] }),
            ]);
            navigate(back, { replace: true });
          }}
        />
      )}
    </div>
  );
}

/** Switch own list/detail routes with actor-scoped queries and keep offline mutations disabled. */
export function SupportDeskPage({ staff = false }: { staff?: boolean }) {
  const { session } = useAuth();
  const { id } = useParams();
  const actor = session?.user.id ?? "";
  if (!actor) return null;
  if (id)
    return (
      <TicketDetail
        key={`${actor}:${id}`}
        actor={actor}
        id={id}
        staff={staff}
      />
    );
  return staff ? (
    <StaffTicketList key={actor} actor={actor} />
  ) : (
    <TicketList key={actor} actor={actor} staff={false} />
  );
}

function StaffTicketList({ actor }: { actor: string }) {
  const { t } = useTranslation("support");
  const context = useQuery(supportContextQuery(actor));
  if (context.isError)
    return <ErrorState retry={() => void context.refetch()} />;
  if (context.isPending) return <Loading />;
  if (!context.data.can_manage)
    return <Notice kind="error">{t("denied")}</Notice>;
  return <TicketList actor={actor} context={context.data} staff />;
}
