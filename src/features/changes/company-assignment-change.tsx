/** Company proposal entry and management decision for the same assignment history. */
import { useId, useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { Session } from "@supabase/supabase-js";
import { GitCompareArrows, Plus } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { Field, Notice, TextLink } from "../../components/common";
import { SessionScroll } from "../../components/session-scroll";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { dateTime, money } from "../../lib/dates";
import { useOnline } from "../../lib/online";
import { useAuth } from "../auth/auth-context";
import { sessionCacheBoundary } from "../auth/session-cache-boundary";
import { parseInvoiceAmountCents } from "../commercial/invoice-submission";
import { checkJobSessions, localSessionTime } from "../jobs/session-schedule";
import {
  changeCandidatesQuery,
  changesQuery,
  refreshAssignmentChanges,
} from "./api";
import {
  decideCompanyAssignmentChange,
  submitCompanyAssignmentChange,
  type CompanyAssignmentChangeInput,
} from "./company-assignment-change-api";
import type { AssignmentChange, ChangeCandidate } from "./schema";
import { useRequest } from "./use-request";
import "./i18n";
import "./company-assignment-change-i18n";
import "./company-assignment-change.css";

type ChangeGroup =
  "assignmentTitle" | "dates" | "location" | "scope" | "pricing";
type Price = NonNullable<ChangeCandidate["customer_price"]>;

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

export function CompanyAssignmentChanges({ jobId }: { jobId: string }) {
  const { t, i18n } = useTranslation("companyAssignmentChanges");
  const { t: changeText } = useTranslation("changes");
  const { session } = useAuth();
  const actor = session!.user.id;
  const candidates = useQuery(changeCandidatesQuery(actor));
  const history = useQuery(changesQuery(actor));
  // Both projections are permission-checked by the server. A failing read
  // must not show any retained state or permit submission from a stale row.
  if (!candidates.isSuccess || !history.isSuccess) return null;
  const matching = candidates.data.filter(
    (candidate) =>
      candidate.company_change_editable && candidate.current.job_id === jobId,
  );
  const prior = history.data.filter(
    ({ review_mode, original }) =>
      review_mode === "management" && original.job_id === jobId,
  );
  if (!matching.length && !prior.length) return null;
  return (
    <section className="panel changes-linked company-change-requests">
      <h2>{t("panel")}</h2>
      {prior.map((request) => (
        <p key={request.id}>
          <TextLink to={`/changes/${request.id}`}>
            {changeText(request.status)} ·{" "}
            {dateTime(
              request.created_at,
              i18n.language,
              request.original.time_zone,
            )}
          </TextLink>
        </p>
      ))}
      <CompanyAssignmentChangeLauncher candidates={matching} />
    </section>
  );
}

type LauncherProps = {
  candidates: readonly ChangeCandidate[];
  initialClaim?: string;
  routeOpen?: boolean;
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
      <Button
        type="button"
        variant="secondary"
        disabled={!online}
        onClick={() => setOpen(true)}
      >
        <GitCompareArrows size={17} aria-hidden="true" />
        {t("title")}
      </Button>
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
    initial.current.sessions.map((session, index) => ({
      id: String(index),
      starts_at: localSessionTime(session.starts_at, initial.time_zone),
      ends_at: localSessionTime(session.ends_at, initial.time_zone),
    })),
  );
  const [validation, setValidation] = useState<string>();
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
      const originals = initial.current.sessions.map((session, index) => ({
        ...session,
        id: String(index),
      }));
      const checked = checkJobSessions(rows, initial.time_zone, originals);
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
      if (
        JSON.stringify(checked.sessions) !==
        JSON.stringify(initial.current.sessions)
      )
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
            value={scope}
            rows={3}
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
