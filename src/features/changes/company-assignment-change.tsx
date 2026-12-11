/** Company proposal entry and management decision for the same assignment history. */
import { useId, useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { Session } from "@supabase/supabase-js";
import { GitCompareArrows, Plus } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import {
  ErrorState,
  Field,
  Loading,
  Notice,
  TextLink,
} from "../../components/common";
import { SessionScroll } from "../../components/session-scroll";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { saveJson } from "../../lib/blob-download";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { compareScheduleInstants, dateTime, money } from "../../lib/dates";
import { useOnline } from "../../lib/online";
import { useAuth } from "../auth/auth-context";
import { sessionCacheBoundary } from "../auth/session-cache-boundary";
import { parseInvoiceAmountCents } from "../commercial/invoice-submission";
import {
  checkJobSessions,
  localSessionTime,
  type SessionWindow,
} from "../jobs/session-schedule";
import {
  changeCandidatesQuery,
  changeCasePageQuery,
  refreshAssignmentChanges,
} from "./api";
import { CasePageNavigation } from "./case-page-navigation";
import { useCasePageNavigation } from "./use-case-page-navigation";
import {
  decideCompanyAssignmentChange,
  submitCompanyAssignmentChange,
  type CompanyAssignmentChangeInput,
} from "./company-assignment-change-api";
import {
  assignmentChangeJsonFormat,
  assignmentChangeJsonLimit,
  readAssignmentChangeJson,
} from "./company-assignment-change-json";
import type { AssignmentChange, ChangeCandidate } from "./schema";
import { useRequest } from "./use-request";
import "./i18n";
import "./company-assignment-change-i18n";
import "./company-assignment-change.css";

type ChangeGroup =
  "assignmentTitle" | "dates" | "location" | "scope" | "pricing";
type Price = NonNullable<ChangeCandidate["customer_price"]>;
type SessionRow = SessionWindow & { id: string; exact?: SessionWindow };

function sessionRows(sessions: readonly SessionWindow[], zone: string) {
  return sessions.map((exact, index): SessionRow => ({
    id: String(index),
    starts_at: localSessionTime(exact.starts_at, zone),
    ends_at: localSessionTime(exact.ends_at, zone),
    exact,
  }));
}

function checkSessionRows(rows: SessionRow[], zone: string) {
  const exact = rows.flatMap(({ id, exact }) =>
    exact ? [{ id, ...exact }] : [],
  );
  return checkJobSessions(rows, zone, exact);
}

function sameSessions(current: SessionWindow[], proposed: SessionWindow[]) {
  return (
    current.length === proposed.length &&
    current.every(
      (session, index) =>
        compareScheduleInstants(
          session.starts_at,
          proposed[index].starts_at,
        ) === 0 &&
        compareScheduleInstants(session.ends_at, proposed[index].ends_at) === 0,
    )
  );
}

function CompanyChangeError({ error }: { error: unknown }) {
  const { t } = useTranslation("companyAssignmentChanges");
  const code =
    error && typeof error === "object" && "code" in error ? error.code : "";
  const message =
    code === "40001" || code === "PT409"
      ? "conflict"
      : code === "23P01"
        ? "overlap"
        : ["22023", "42501", "55000"].includes(String(code))
          ? "unavailable"
          : "failure";
  return <Notice kind="error">{t(message)}</Notice>;
}

/** Keep the exact assignment's proposal available independently of optional history. */
export function CompanyAssignmentChanges({
  jobId,
  ownedDispatch = false,
}: {
  jobId: string;
  ownedDispatch?: boolean;
}) {
  const { t, i18n } = useTranslation("companyAssignmentChanges");
  const { t: changeText } = useTranslation("changes");
  const common = useTranslation().t;
  const { session } = useAuth();
  const actor = session!.user.id;
  const online = useOnline();
  const [showHistory, setShowHistory] = useState(false);
  const navigation = useCasePageNavigation(`${actor}:${jobId}`);
  const candidates = useQuery({
    ...changeCandidatesQuery(actor, { jobId }),
    enabled: online,
  });
  const historyOptions = changeCasePageQuery(actor, {
    history: null,
    jobId,
    companyOnly: true,
    cursor: navigation.cursor,
  });
  const history = useQuery({
    ...historyOptions,
    enabled: online && (showHistory || !ownedDispatch),
    refetchInterval: showHistory && historyOptions.refetchInterval,
  });
  const matching = candidates.isSuccess
    ? candidates.data.filter(
        (candidate) =>
          candidate.company_change_editable &&
          candidate.current.job_id === jobId,
      )
    : [];
  const prior = history.isSuccess ? history.data.items : [];
  if (!ownedDispatch && !matching.length && !prior.length && !showHistory)
    return null;
  return (
    <section className="panel changes-linked company-change-requests">
      <h2>{t("panel")}</h2>
      {online && candidates.isPending && <Loading />}
      {online && candidates.isError && (
        <ErrorState
          retry={
            isDatabasePermissionDenied(candidates.error)
              ? undefined
              : () => void candidates.refetch()
          }
        />
      )}
      <CompanyAssignmentChangeLauncher candidates={matching} />
      <details onToggle={(event) => setShowHistory(event.currentTarget.open)}>
        <summary>{t("requestHistory")}</summary>
        {showHistory &&
          (!online ? (
            <Notice>{common("offline")}</Notice>
          ) : history.isPending ? (
            <Loading />
          ) : history.isError ? (
            <ErrorState
              retry={
                isDatabasePermissionDenied(history.error)
                  ? undefined
                  : () => void history.refetch()
              }
            />
          ) : prior.length ? (
            <ul className="session-list">
              {prior.map((request) => (
                <li key={request.id}>
                  <TextLink to={`/changes/${request.id}`}>
                    {changeText(request.status)} ·{" "}
                    {dateTime(
                      request.created_at,
                      i18n.language,
                      request.original.time_zone,
                    )}
                  </TextLink>
                </li>
              ))}
            </ul>
          ) : (
            <p className="muted">{t("noRequestHistory")}</p>
          ))}
        {showHistory && online && (
          <CasePageNavigation
            navigation={navigation}
            nextCursor={history.isSuccess ? history.data.next_cursor : null}
          />
        )}
      </details>
    </section>
  );
}

type LauncherProps = {
  candidates: readonly ChangeCandidate[];
  initialClaim?: string;
  routeOpen?: boolean;
  hideTrigger?: boolean;
  onRouteClose?: () => void;
};

export function CompanyAssignmentChangeLauncher(props: LauncherProps) {
  const { session } = useAuth();
  const eligible = props.candidates.filter(
    ({ company_change_editable }) => company_change_editable,
  );
  if (!session || !eligible.length) return null;
  const boundary = sessionCacheBoundary(session.access_token) ?? "local";
  return (
    <CompanyAssignmentChangeDialog
      {...props}
      key={`${session.user.id}:${boundary}:${props.initialClaim ?? ""}`}
      session={session}
      candidates={eligible}
    />
  );
}

function CompanyAssignmentChangeDialog({
  candidates,
  session,
  initialClaim,
  routeOpen,
  hideTrigger,
  onRouteClose,
}: LauncherProps & { session: Session }) {
  const { t } = useTranslation("companyAssignmentChanges");
  const online = useOnline();
  const id = useId();
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [selection, select] = useState(initialClaim ?? "");
  const candidate =
    candidates.find(({ claim_id }) => claim_id === selection) ??
    (!selection ? candidates[0] : undefined);
  return (
    <>
      {!hideTrigger && (
        <Button
          type="button"
          variant="secondary"
          disabled={!online}
          onClick={() => setOpen(true)}
        >
          <GitCompareArrows size={17} aria-hidden="true" />
          {t("title")}
        </Button>
      )}
      <Dialog
        open={open || Boolean(routeOpen)}
        title={t("title")}
        description={t("description")}
        closeDisabled={busy}
        onOpenChange={(next) => {
          setOpen(next);
          if (!next && routeOpen) onRouteClose?.();
        }}
        wide
      >
        {(open || routeOpen) && (
          <div className="company-change-form">
            {candidates.length > 1 && (
              <Field id={`${id}-assignment`} label={t("assignment")}>
                <select
                  value={candidate?.claim_id ?? ""}
                  disabled={busy}
                  onChange={(event) => select(event.target.value)}
                >
                  {!candidate && <option value="">{t("notProvided")}</option>}
                  {candidates.map(({ claim_id, title, lecturer_name }) => (
                    <option key={claim_id} value={claim_id}>
                      {[title, lecturer_name].filter(Boolean).join(" · ")}
                    </option>
                  ))}
                </select>
              </Field>
            )}
            {candidate ? (
              <>
                {candidates.length === 1 && (
                  <p>
                    <strong>{candidate.title}</strong>
                  </p>
                )}
                <CompanyAssignmentChangeForm
                  key={candidate.claim_id}
                  candidate={candidate}
                  session={session}
                  onPending={setBusy}
                />
              </>
            ) : (
              <Notice kind="error">{t("unavailable")}</Notice>
            )}
          </div>
        )}
      </Dialog>
    </>
  );
}

function CompanyAssignmentChangeForm({
  candidate,
  session,
  onPending,
}: {
  candidate: ChangeCandidate;
  session: Session;
  onPending: (pending: boolean) => void;
}) {
  const { t, i18n } = useTranslation("companyAssignmentChanges");
  const { t: changeText } = useTranslation("changes");
  const online = useOnline();
  const client = useQueryClient();
  const id = useId();
  const request = useRequest();
  const [initial] = useState(candidate);
  const [groups, setGroups] = useState<ChangeGroup[]>([]);
  const [reason, setReason] = useState("");
  const [title, setTitle] = useState(initial.current.title);
  const [location, setLocation] = useState(initial.current.location);
  const [scope, setScope] = useState(initial.current.scope);
  const [rate, setRate] = useState(
    String(initial.customer_price?.amount ?? ""),
  );
  const [total, setTotal] = useState(
    String(initial.customer_price?.total_amount ?? ""),
  );
  const [rows, setRows] = useState(() =>
    sessionRows(initial.current.sessions, initial.time_zone),
  );
  const [validation, setValidation] = useState<string>();
  const [jsonText, setJsonText] = useState("");
  const [jsonFeedback, setJsonFeedback] = useState<string>();
  const [readingJson, setReadingJson] = useState(false);
  const mutation = useMutation({
    gcTime: 0,
    retry: false,
    networkMode: "always",
    mutationFn: (payload: CompanyAssignmentChangeInput) =>
      submitCompanyAssignmentChange(
        session,
        initial.claim_id,
        payload,
        request({ claim: initial.claim_id, ...payload }),
      ),
    onSuccess: () => {
      void refreshAssignmentChanges(client);
    },
    onSettled: () => onPending(false),
  });
  const price = initial.customer_price;
  const selectable: ChangeGroup[] = [
    "assignmentTitle",
    ...(initial.schedule_editable ? ["dates" as const] : []),
    ...(!initial.current.location_hidden ? ["location" as const] : []),
    "scope",
    ...(price ? ["pricing" as const] : []),
  ];
  const include = (group: ChangeGroup) => groups.includes(group);
  const jsonVersion = initial.company_source_version;
  const staleJsonVersion = jsonVersion !== candidate.company_source_version;
  const jsonNotice = staleJsonVersion ? "jsonStale" : jsonFeedback;

  function downloadJsonExample() {
    setJsonFeedback(undefined);
    try {
      saveJson(
        {
          format: assignmentChangeJsonFormat,
          version: 1,
          claim_id: initial.claim_id,
          source_version: jsonVersion,
          reason: "",
          changes: { scope: initial.current.scope },
        },
        "assignment-change-request.json",
      );
    } catch {
      setJsonFeedback("jsonDownloadFailed");
    }
  }

  async function readJsonFile(file: File) {
    if (file.size > assignmentChangeJsonLimit) {
      setJsonFeedback("jsonInvalid");
      return;
    }
    setReadingJson(true);
    setJsonFeedback(undefined);
    try {
      setJsonText(await file.text());
    } catch {
      setJsonFeedback("jsonInvalid");
    } finally {
      setReadingJson(false);
    }
  }

  function loadJson() {
    const proposal = readAssignmentChangeJson(jsonText);
    if (!proposal) return setJsonFeedback("jsonInvalid");
    if (proposal.claim_id !== initial.claim_id)
      return setJsonFeedback("jsonWrongAssignment");
    if (proposal.source_version !== jsonVersion || staleJsonVersion)
      return setJsonFeedback("jsonStale");

    const changes = proposal.changes;
    const hasPrice =
      changes.gross_amount !== undefined ||
      changes.gross_total_amount !== undefined;
    if (
      (changes.sessions && !selectable.includes("dates")) ||
      (changes.location !== undefined && !selectable.includes("location")) ||
      (hasPrice && !price)
    )
      return setJsonFeedback("jsonUnavailable");
    if (
      price?.rate_unit === "fixed_total" &&
      changes.gross_amount !== undefined &&
      changes.gross_total_amount !== undefined &&
      changes.gross_amount !== changes.gross_total_amount
    )
      return setJsonFeedback("priceError");

    const nextRows = sessionRows(
      changes.sessions ?? initial.current.sessions,
      initial.time_zone,
    );
    if (
      changes.sessions &&
      "issue" in checkSessionRows(nextRows, initial.time_zone)
    )
      return setJsonFeedback("dateError");

    const nextGroups: ChangeGroup[] = [];
    if (changes.title !== undefined) nextGroups.push("assignmentTitle");
    if (changes.location !== undefined) nextGroups.push("location");
    if (changes.scope !== undefined) nextGroups.push("scope");
    if (changes.sessions) nextGroups.push("dates");
    if (hasPrice) nextGroups.push("pricing");
    setGroups(nextGroups);
    setReason(proposal.reason ?? "");
    setTitle(changes.title ?? initial.current.title);
    setLocation(changes.location ?? initial.current.location);
    setScope(changes.scope ?? initial.current.scope);
    setRows(nextRows);
    setRate(
      String(
        changes.gross_amount ??
          (price?.rate_unit === "fixed_total"
            ? changes.gross_total_amount
            : undefined) ??
          price?.amount ??
          "",
      ),
    );
    setTotal(String(changes.gross_total_amount ?? price?.total_amount ?? ""));
    setValidation(undefined);
    setJsonFeedback("jsonLoaded");
  }

  function showInvalid(message: string, field?: string) {
    setValidation(message);
    if (field) document.getElementById(`${id}-${field}`)?.focus();
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!online || mutation.isPending || mutation.isSuccess) return;
    if (reason.trim().length < 5) {
      showInvalid("reasonError", "reason");
      return;
    }
    if (!groups.length) {
      setValidation("chooseChange");
      return;
    }
    const changes: CompanyAssignmentChangeInput["changes"] = {};
    if (include("assignmentTitle")) {
      if (!title.trim()) {
        showInvalid("titleError", "title");
        return;
      }
      if (title.trim() !== initial.current.title) changes.title = title.trim();
    }
    if (include("location") && location.trim() !== initial.current.location)
      changes.location = location.trim();
    if (include("scope") && scope.trim() !== initial.current.scope)
      changes.scope = scope.trim();
    if (include("dates")) {
      const checked = checkSessionRows(rows, initial.time_zone);
      if ("issue" in checked) {
        const input =
          checked.issue === "scheduleEnd" || checked.issue === "scheduleOrder"
            ? "ends_at"
            : "starts_at";
        showInvalid(
          "dateError",
          "index" in checked ? `${rows[checked.index].id}-${input}` : undefined,
        );
        return;
      }
      if (!sameSessions(initial.current.sessions, checked.sessions))
        changes.sessions = checked.sessions;
    }
    if (include("pricing") && price) {
      const amountCents = parseInvoiceAmountCents(rate);
      const totalCents =
        price.rate_unit === "fixed_total"
          ? amountCents
          : parseInvoiceAmountCents(total);
      if (!amountCents || !totalCents) {
        showInvalid(
          "priceError",
          !amountCents || price.rate_unit === "fixed_total" ? "rate" : "total",
        );
        return;
      }
      if (
        amountCents !== Math.round(price.amount * 100) ||
        totalCents !== Math.round(price.total_amount * 100)
      ) {
        changes.gross_amount = amountCents / 100;
        changes.gross_total_amount = totalCents / 100;
        changes.rate_unit = price.rate_unit;
      }
    }
    if (!Object.keys(changes).length) {
      setValidation("sameValues");
      return;
    }
    setValidation(undefined);
    onPending(true);
    mutation.mutate({
      reason: reason.trim(),
      source_version: initial.company_source_version ?? undefined,
      changes,
    });
  }

  if (mutation.data)
    return (
      <div className="company-change-fields">
        <Notice>{t("sent")}</Notice>
        <Button asChild variant="secondary">
          <Link to={`/changes/${mutation.data}`}>{t("open")}</Link>
        </Button>
      </div>
    );

  return (
    <form className="company-change-form" onSubmit={submit} noValidate>
      {jsonVersion != null && (
        <details>
          <summary>{t("jsonImport")}</summary>
          <fieldset disabled={mutation.isPending || readingJson}>
            <p>{t("jsonHelp")}</p>
            <Field id={`${id}-json-file`} label={t("jsonFile")}>
              <input
                type="file"
                accept=".json,application/json"
                onChange={(event) => {
                  const file = event.target.files?.[0];
                  event.target.value = "";
                  if (file) void readJsonFile(file);
                }}
              />
            </Field>
            <Field id={`${id}-json`} label={t("jsonText")}>
              <textarea
                rows={5}
                spellCheck={false}
                value={jsonText}
                onChange={(event) => {
                  setJsonText(event.target.value);
                  setJsonFeedback(undefined);
                }}
              />
            </Field>
            <div className="page-actions">
              {!staleJsonVersion && (
                <Button
                  type="button"
                  variant="secondary"
                  onClick={downloadJsonExample}
                >
                  {t("jsonExample")}
                </Button>
              )}
              <Button
                type="button"
                variant="secondary"
                onClick={loadJson}
                disabled={staleJsonVersion || !jsonText.trim()}
              >
                {t("jsonLoad")}
              </Button>
            </div>
            {jsonNotice && (
              <Notice kind={jsonNotice === "jsonLoaded" ? undefined : "error"}>
                {t(jsonNotice)}
              </Notice>
            )}
          </fieldset>
        </details>
      )}
      <Field
        id={`${id}-reason`}
        label={t("reason")}
        hint={t("reasonHelp")}
        error={validation === "reasonError" ? t("reasonError") : undefined}
      >
        <textarea
          required
          rows={3}
          minLength={5}
          maxLength={2000}
          value={reason}
          disabled={mutation.isPending}
          onChange={(event) => setReason(event.target.value)}
        />
      </Field>
      <fieldset disabled={mutation.isPending}>
        <legend>{t("details")}</legend>
        {selectable.map((group) => (
          <label className="checkbox-label" key={group}>
            <input
              type="checkbox"
              checked={include(group)}
              onChange={(event) =>
                setGroups((current) =>
                  event.target.checked
                    ? [...current, group]
                    : current.filter((value) => value !== group),
                )
              }
            />
            {t(group)}
          </label>
        ))}
      </fieldset>
      {include("assignmentTitle") && (
        <Field
          id={`${id}-title`}
          label={t("assignmentTitle")}
          error={validation === "titleError" ? t("titleError") : undefined}
        >
          <input
            value={title}
            maxLength={200}
            disabled={mutation.isPending}
            onChange={(event) => setTitle(event.target.value)}
          />
        </Field>
      )}
      {include("location") && (
        <Field id={`${id}-location`} label={t("location")}>
          <input
            value={location}
            maxLength={500}
            disabled={mutation.isPending}
            onChange={(event) => setLocation(event.target.value)}
          />
        </Field>
      )}
      {include("scope") && (
        <Field id={`${id}-scope`} label={t("scope")}>
          <textarea
            className="company-change-scope"
            value={scope}
            rows={6}
            maxLength={12000}
            disabled={mutation.isPending}
            onChange={(event) => setScope(event.target.value)}
          />
        </Field>
      )}
      {include("dates") && (
        <fieldset disabled={mutation.isPending}>
          <legend>{t("dates")}</legend>
          <p>{t("dateHelp", { zone: initial.time_zone })}</p>
          <SessionScroll label={t("dates")}>
            <div className="company-change-fields">
              {rows.map((row, index) => (
                <div className="company-change-session" key={row.id}>
                  {(["starts_at", "ends_at"] as const).map((field) => (
                    <Field
                      key={field}
                      id={`${id}-${row.id}-${field}`}
                      label={t(field === "starts_at" ? "start" : "end", {
                        number: index + 1,
                      })}
                    >
                      <input
                        type="datetime-local"
                        value={row[field]}
                        onChange={(event) => {
                          const value = event.target.value;
                          setRows((current) =>
                            current.map((item) =>
                              item.id === row.id
                                ? { ...item, [field]: value }
                                : item,
                            ),
                          );
                        }}
                      />
                    </Field>
                  ))}
                  <Button
                    type="button"
                    variant="ghost"
                    className="company-change-remove"
                    disabled={rows.length <= 1}
                    onClick={() =>
                      setRows((current) =>
                        current.filter(({ id }) => id !== row.id),
                      )
                    }
                  >
                    {t("removeDate", { number: index + 1 })}
                  </Button>
                </div>
              ))}
            </div>
          </SessionScroll>
          <div className="page-actions">
            <Button
              type="button"
              variant="secondary"
              disabled={rows.length >= 60}
              onClick={() =>
                setRows((current) => [
                  ...current,
                  { id: crypto.randomUUID(), starts_at: "", ends_at: "" },
                ])
              }
            >
              <Plus size={16} aria-hidden="true" />
              {t("addDate")}
            </Button>
          </div>
        </fieldset>
      )}
      {include("pricing") && price && (
        <fieldset disabled={mutation.isPending}>
          <legend>{t("pricing")}</legend>
          <p>{t("separatePriceReview")}</p>
          <p>
            {t("originalPrice", {
              price: money(price.amount, price.currency, i18n.language),
              unit: changeText(price.rate_unit),
            })}
          </p>
          <Field
            id={`${id}-rate`}
            label={
              price.rate_unit === "fixed_total"
                ? t("totalAmount")
                : t("unitAmount")
            }
            hint={price.currency}
          >
            <input
              inputMode="decimal"
              value={rate}
              onChange={(event) => setRate(event.target.value)}
            />
          </Field>
          {price.rate_unit !== "fixed_total" && (
            <Field
              id={`${id}-total`}
              label={t("totalAmount")}
              hint={price.currency}
            >
              <input
                inputMode="decimal"
                value={total}
                onChange={(event) => setTotal(event.target.value)}
              />
            </Field>
          )}
        </fieldset>
      )}
      {validation && !["reasonError", "titleError"].includes(validation) && (
        <Notice kind="error">{t(validation)}</Notice>
      )}
      {mutation.isError && <CompanyChangeError error={mutation.error} />}
      {!online && <Notice kind="error">{t("offline")}</Notice>}
      {mutation.isPending && <p role="status">{t("working")}</p>}
      <div className="page-actions">
        <Button type="submit" disabled={!online || mutation.isPending}>
          {t("submit")}
        </Button>
      </div>
    </form>
  );
}

export function CompanyAssignmentPriceValue({
  price,
}: {
  price: Price | null;
}) {
  const { t, i18n } = useTranslation("companyAssignmentChanges");
  const { t: changeText } = useTranslation("changes");
  if (!price) return <>{t("notProvided")}</>;
  return (
    <div className="company-change-price">
      <strong>
        {money(price.total_amount, price.currency, i18n.language)}
      </strong>
      {price.rate_unit !== "fixed_total" && (
        <span>
          {money(price.amount, price.currency, i18n.language)} ·{" "}
          {changeText(price.rate_unit)}
        </span>
      )}
    </div>
  );
}

export function CompanyAssignmentChangeReview({
  change,
}: {
  change: AssignmentChange;
}) {
  const { t } = useTranslation("companyAssignmentChanges");
  const { session } = useAuth();
  const client = useQueryClient();
  const online = useOnline();
  const id = useId();
  const request = useRequest();
  const [note, setNote] = useState("");
  const [confirmed, setConfirmed] = useState(false);
  const mutation = useMutation({
    gcTime: 0,
    retry: false,
    networkMode: "always",
    mutationFn: (action: "approve" | "reject") => {
      const details = {
        action,
        version: change.version,
        id: change.id,
        note: note.trim(),
      };
      return decideCompanyAssignmentChange(
        session!,
        details.id,
        details.action,
        details.version,
        details.note,
        request(details),
      );
    },
    onSuccess: () => {
      void refreshAssignmentChanges(client);
    },
  });
  if (!change.can_review || !session) return null;
  const disabled = !online || mutation.isPending || mutation.isSuccess;
  const mayApprove = change.can_approve !== false;
  return (
    <section
      className="panel company-change-review"
      aria-labelledby={`${id}-title`}
    >
      <h2 id={`${id}-title`}>{t("decision")}</h2>
      <Field id={`${id}-note`} label={t("decisionReason")} hint={t("optional")}>
        <textarea
          rows={3}
          maxLength={2000}
          value={note}
          disabled={disabled}
          onChange={(event) => setNote(event.target.value)}
        />
      </Field>
      {mayApprove ? (
        <label className="checkbox-label">
          <input
            type="checkbox"
            checked={confirmed}
            disabled={disabled}
            onChange={(event) => setConfirmed(event.target.checked)}
          />
          {t("review")}
        </label>
      ) : (
        <p>{t("separatePriceReview")}</p>
      )}
      {mutation.isError && <CompanyChangeError error={mutation.error} />}
      {mutation.isPending && <p role="status">{t("working")}</p>}
      {mutation.isSuccess && <Notice>{t("decisionSaved")}</Notice>}
      <div className="page-actions">
        {mayApprove && (
          <Button
            type="button"
            disabled={disabled || !confirmed}
            onClick={() => mutation.mutate("approve")}
          >
            {t("approve")}
          </Button>
        )}
        <Button
          type="button"
          variant="danger"
          disabled={disabled || note.trim().length < 5}
          onClick={() => mutation.mutate("reject")}
        >
          {t("reject")}
        </Button>
      </div>
    </section>
  );
}
