/** Company evidence is submitted separately from the authorized accounting decision. */
import type { Session } from "@supabase/supabase-js";
import { useEffect, useId, useMemo, useRef, useState } from "react";
import {
  useInfiniteQuery,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Download, Plus } from "lucide-react";
import { z } from "zod";
import {
  ErrorState,
  Field,
  Loading,
  Notice,
  PageHeading,
} from "../../components/common";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { saveBlob } from "../../lib/blob-download";
import { mergeCursorItems } from "../../lib/cursor-rows";
import { dateTime, money } from "../../lib/dates";
import { useOnline } from "../../lib/online";
import { canRetryNextPage } from "../../lib/paged-read";
import { useRequestKey } from "../../lib/request-key";
import { useAuth } from "../auth/auth-context";
import { checkedMutationSession } from "../auth/mutation-session";
import { matchesNativeSession } from "../auth/session-cache-boundary";
import {
  downloadDocument,
  type PortalDocument,
  uploadDocument,
} from "../files/api";
import { accountingKeys } from "./api";
import { accountingAmount, accountingCents, accountingDecimal } from "./schema";
import { CustomerInvoiceMetadata } from "./customer-invoice-metadata";
import {
  decideInvoiceIntake,
  intakeAgreements,
  intakeCompanies,
  intakeReviewAccess,
  invoiceIntakes,
  submitInvoiceIntake,
} from "./company-invoice-intake-api";
import {
  intakeStatuses,
  type IntakeAgreement,
  type IntakeAgreementCursor,
  type IntakeCursor,
  type IntakeDecision,
  type IntakePayload,
  type IntakeRow,
  type IntakeStatus,
} from "./company-invoice-intake-schema";
import "./i18n";
import "./company-invoice-intake-i18n";
import "./accounting.css";

/** Preserve state across a normal token refresh, but never across a native account change. */
function useIntakeSession() {
  const { session } = useAuth();
  const [identity, setIdentity] = useState({ session, revision: 0 });
  if (
    session !== identity.session &&
    (!identity.session || !matchesNativeSession(identity.session, session))
  ) {
    setIdentity({ session, revision: identity.revision + 1 });
  }
  return { session, key: `${session?.user.id}:${identity.revision}` };
}

const intakeKeys = (actor: string) =>
  ["company-invoice-intake", actor] as const;

/** Treat conflicts reported by PostgreSQL separately from uncertain transport failures. */
function isIntakeConflict(error: unknown) {
  return (
    typeof error === "object" &&
    error !== null &&
    "code" in error &&
    ["40001", "PT409"].includes(String(error.code))
  );
}

/** Use the current session, selected company and status for every cursor read. */
function useIntakePages(
  session: Session,
  sessionKey: string,
  company: string | null | undefined,
  status: IntakeStatus | null,
  enabled: boolean,
) {
  const queryKey = [
    ...intakeKeys(session.user.id),
    sessionKey,
    "history",
    company === null ? "review" : "company",
    company,
    status,
  ] as const;
  const query = useInfiniteQuery({
    queryKey,
    initialPageParam: null as IntakeCursor | null,
    queryFn: ({ pageParam, signal }) => {
      if (company === undefined) throw new Error("intake_company_required");
      return invoiceIntakes(session, company, status, pageParam, signal);
    },
    getNextPageParam: (last) => last.next_cursor ?? undefined,
    enabled: enabled && company !== undefined,
    retry: false,
  });
  const retryNext = canRetryNextPage(query);
  const failed = query.isError && !retryNext;
  const pages = failed ? undefined : query.data?.pages;
  const items = useMemo(() => mergeCursorItems(pages), [pages]);
  return { queryKey, query, retryNext, failed, items };
}

function Amount({ value, currency }: { value: string; currency: string }) {
  const { i18n } = useTranslation();
  return money(Number(value), currency, i18n.language);
}

function InvoiceEvidence({
  row,
  session,
}: {
  row: IntakeRow;
  session: Session;
}) {
  const { t } = useTranslation("companyInvoiceIntake");
  const online = useOnline();
  const [deliveryFailed, setDeliveryFailed] = useState(false);
  const save = useMutation({
    gcTime: 0,
    networkMode: "always",
    retry: false,
    mutationFn: async () => {
      if (!row.document_id || !row.document_version_id)
        throw new Error("intake_pdf_missing");
      const blob = await downloadDocument(
        row.document_id,
        row.document_version_id,
        undefined,
        session,
      );
      await checkedMutationSession(session.user.id, session);
      return blob;
    },
  });
  if (!row.document_id || !row.document_version_id) return null;
  return (
    <>
      <Button
        type="button"
        variant="secondary"
        disabled={!online || save.isPending}
        onClick={() => {
          setDeliveryFailed(false);
          save.mutate(undefined, {
            onSuccess(blob) {
              try {
                saveBlob(blob, row.pdf_name ?? "invoice.pdf");
              } catch {
                setDeliveryFailed(true);
              } finally {
                save.reset();
              }
            },
          });
        }}
      >
        <Download size={16} aria-hidden="true" />
        {t("download")}
      </Button>
      {(save.isError || deliveryFailed) && (
        <Notice kind="error">{t("downloadError")}</Notice>
      )}
    </>
  );
}

function InvoiceDetails({ row }: { row: IntakeRow }) {
  const { t } = useTranslation(["accounting", "companyInvoiceIntake"]);
  return (
    <dl className="accounting-settlement-values">
      <dt>{t("issued")}</dt>
      <dd>
        <time dateTime={row.issued_on}>{row.issued_on}</time>
      </dd>
      <dt>{t("due")}</dt>
      <dd>
        <time dateTime={row.due_on}>{row.due_on}</time>
      </dd>
      <dt>{t("accepted")}</dt>
      <dd>
        <Amount value={row.accepted_amount} currency={row.currency} />
      </dd>
      <dt>{t("total")}</dt>
      <dd>
        <Amount value={row.total_amount} currency={row.currency} />
      </dd>
      {row.difference_reason && (
        <>
          <dt>{t("difference")}</dt>
          <dd>{row.difference_reason}</dd>
        </>
      )}
      {row.review_reason && (
        <>
          <dt>{t("companyInvoiceIntake:reviewReason")}</dt>
          <dd>{row.review_reason}</dd>
        </>
      )}
    </dl>
  );
}

function InvoiceIntakeList({
  history,
  session,
  onReview,
}: {
  history: ReturnType<typeof useIntakePages>;
  session: Session;
  onReview?: (row: IntakeRow) => void;
}) {
  const { t, i18n } = useTranslation("companyInvoiceIntake");
  const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
  const { query, retryNext, failed, items } = history;
  const list = useRef<HTMLDivElement>(null);
  const paging = useRef<{
    previous: Set<string>;
    opener: HTMLButtonElement;
  } | null>(null);
  useEffect(() => {
    const request = paging.current;
    if (!request || query.isFetching) return;
    paging.current = null;
    const active = document.activeElement;
    if (
      !query.isSuccess ||
      (active !== request.opener && active !== document.body)
    )
      return;
    const next = Array.from(
      list.current?.querySelectorAll<HTMLElement>("[data-intake-id]") ?? [],
    ).find((heading) => !request.previous.has(heading.dataset.intakeId ?? ""));
    next?.focus();
  }, [items, query.isFetching, query.isSuccess]);
  if (query.isPending) return <Loading />;
  if (failed) return <ErrorState retry={() => void query.refetch()} />;
  const canLoadMore = query.hasNextPage || retryNext;
  if (!items.length && !canLoadMore)
    return <p className="accounting-hint">{t("empty")}</p>;
  return (
    <>
      <div className="accounting-grid" ref={list}>
        {items.map((row) => (
          <article className="accounting-card" key={row.id}>
            <h3 data-intake-id={row.id} tabIndex={-1}>
              {row.number}
            </h3>
            <p>
              {row.organisation_name} · <strong>{t(row.status)}</strong>
            </p>
            <p className="accounting-hint">
              {t("submittedOn", {
                date: dateTime(row.submitted_at, i18n.language, zone),
              })}
              {row.reviewed_at && (
                <>
                  {" "}
                  ·{" "}
                  {t("reviewedOn", {
                    date: dateTime(row.reviewed_at, i18n.language, zone),
                  })}
                </>
              )}
            </p>
            <InvoiceDetails row={row} />
            {onReview && row.status === "pending" ? (
              <Button
                type="button"
                variant="secondary"
                onClick={() => onReview(row)}
              >
                {t("reviewInvoice", { number: row.number })}
              </Button>
            ) : (
              <InvoiceEvidence session={session} row={row} />
            )}
          </article>
        ))}
      </div>
      {canLoadMore && (
        <div className="page-actions">
          <Button
            type="button"
            variant="secondary"
            disabled={query.isFetching}
            onClick={(event) => {
              paging.current = {
                previous: new Set(items.map(({ id }) => id)),
                opener: event.currentTarget,
              };
              void query.fetchNextPage({ cancelRefetch: false });
            }}
          >
            {t(
              retryNext
                ? "retryMore"
                : query.isFetchingNextPage
                  ? "loadingMore"
                  : "loadMore",
            )}
          </Button>
        </div>
      )}
    </>
  );
}

const formDefaults = {
  number: "",
  issued: "",
  due: "",
  total: "",
  difference: "",
};
const issueDateSchema = z.iso.date();
// Accept the decimal keys available on local keyboards, then use exact wire cents.
const invoiceAmountInput = z
  .string()
  .trim()
  .transform((value) =>
    value.replace(",", ".").replace(/^\d+$/, "$&.00").replace(/\.\d$/, "$&0"),
  )
  .pipe(accountingDecimal)
  .refine((value) => value !== "0.00");

function SubmissionDialog({
  company,
  session,
  sessionKey,
  onClose,
  onSubmitted,
}: {
  company: { id: string; name: string };
  session: Session;
  sessionKey: string;
  onClose: () => void;
  onSubmitted: () => void;
}) {
  const { t } = useTranslation(["companyInvoiceIntake", "accounting"]);
  const online = useOnline();
  const id = useId();
  const client = useQueryClient();
  const key = useRequestKey();
  const [form, setForm] = useState(formDefaults);
  const [selection, setSelection] = useState<IntakeAgreement[]>([]);
  const [unavailable, setUnavailable] = useState<string[]>([]);
  const [agreementSearch, setAgreementSearch] = useState("");
  const [settledSearch, setSettledSearch] = useState("");
  const search = agreementSearch.trim();
  const typing = search !== settledSearch;
  useEffect(() => {
    if (!typing) return;
    const timeout = window.setTimeout(() => setSettledSearch(search), 250);
    return () => window.clearTimeout(timeout);
  }, [search, typing]);
  const [reviewed, setReviewed] = useState<string | null>(null);
  const [loadingMetadata, setLoadingMetadata] = useState(false);
  const [verifiedPdf, setVerifiedPdf] = useState<PortalDocument>();
  const agreements = useInfiniteQuery({
    queryKey: [
      ...intakeKeys(session.user.id),
      sessionKey,
      "agreements",
      company.id,
      search,
    ],
    initialPageParam: null as IntakeAgreementCursor | null,
    queryFn: ({ pageParam, signal }) =>
      intakeAgreements(session, company.id, search, pageParam, [], signal),
    getNextPageParam: (page) => page.next_cursor ?? undefined,
    enabled: online && !typing,
    retry: false,
  });
  const recheck = useMutation({
    retry: false,
    networkMode: "always",
    mutationFn: (ids: string[]) =>
      intakeAgreements(session, company.id, "", null, ids),
    onSuccess({ selected }, requestedIds) {
      const current = new Map(selected.map((item) => [item.claim_id, item]));
      setSelection((items) =>
        items.map((item) => current.get(item.claim_id) ?? item),
      );
      setUnavailable(requestedIds.filter((claim) => !current.has(claim)));
      setReviewed(null);
    },
  });
  const upload = useMutation({
    gcTime: 0,
    retry: false,
    networkMode: "always",
    mutationFn: async ({
      file,
      clientId,
    }: {
      file: File;
      clientId: string;
    }) => {
      if (
        file.type !== "application/pdf" &&
        !file.name.toLowerCase().endsWith(".pdf")
      )
        throw new Error("invalid_pdf");
      return uploadDocument(file, {
        scope: "personal",
        kind: "material",
        ownerId: session.user.id,
        clientId,
        expectedActor: session.user.id,
        expectedSession: session,
      });
    },
    onSuccess: setVerifiedPdf,
  });
  // A new upload must finish or be abandoned explicitly before any prior PDF is usable.
  const document = upload.isPending || upload.isError ? undefined : verifiedPdf;
  const retryNext = canRetryNextPage(agreements);
  const agreementFailure = agreements.isError && !retryNext;
  const available = new Map<string, IntakeAgreement>();
  if (!typing && !agreementFailure)
    for (const page of agreements.data?.pages ?? [])
      for (const item of page.items) available.set(item.claim_id, item);
  const chosenIds = selection.map(({ claim_id }) => claim_id);
  const chosenKeys = new Set(chosenIds);
  const staleSelection = unavailable.length > 0;
  const chosen = selection
    .filter(({ claim_id }) => !unavailable.includes(claim_id))
    .map((item) => available.get(item.claim_id) ?? item);
  const visibleAgreements =
    agreementFailure || recheck.isError
      ? []
      : [
          ...chosen,
          ...[...available.values()].filter(
            ({ claim_id }) => !chosenKeys.has(claim_id),
          ),
        ];
  const first = chosen[0];
  const accepted = chosen.reduce(
    (sum, item) => sum + accountingCents(item.accepted_charge),
    0n,
  );
  const total = invoiceAmountInput.safeParse(form.total);
  const issuedValid = issueDateSchema.safeParse(form.issued).success;
  const dueValid = issueDateSchema.safeParse(form.due).success;
  const dueTooEarly = issuedValid && dueValid && form.issued > form.due;
  const differenceRequired = Boolean(
    first && total.success && accountingCents(total.data) !== accepted,
  );
  const valid =
    first &&
    !staleSelection &&
    chosen.length <= 50 &&
    chosen.every(({ currency }) => currency === first.currency) &&
    form.number.trim().length > 0 &&
    !/\p{Cc}/u.test(form.number.trim()) &&
    issuedValid &&
    dueValid &&
    !dueTooEarly &&
    total.success &&
    (!differenceRequired || form.difference.trim().length >= 5);
  const payload =
    valid && document?.status === "clean" && document.current_version_id
      ? {
          claim_ids: [...chosenIds].sort(),
          number: form.number.trim(),
          issued_on: form.issued,
          due_on: form.due,
          currency: first.currency,
          total_amount: total.data,
          document_version_id: document.current_version_id,
          difference_reason: form.difference.trim(),
        }
      : null;
  // Bind confirmation to each charge, even if a refresh leaves the sum unchanged.
  const signature = payload
    ? JSON.stringify({
        payload,
        charges: chosen
          .map(({ claim_id, accepted_charge }) => [claim_id, accepted_charge])
          .sort(),
      })
    : null;
  const submission = useMutation({
    gcTime: 0,
    retry: false,
    networkMode: "always",
    mutationFn: async (attempt: {
      payload: IntakePayload;
      signature: string;
    }) => {
      if (reviewed !== attempt.signature) throw new Error("intake_unreviewed");
      return submitInvoiceIntake(
        session,
        company.id,
        attempt.payload,
        key.forInput(attempt.signature),
      );
    },
    onError(error) {
      if (isIntakeConflict(error)) setReviewed(null);
    },
    onSuccess() {
      void client.invalidateQueries({ queryKey: intakeKeys(session.user.id) });
      onSubmitted();
    },
  });
  const saving =
    submission.isPending ||
    upload.isPending ||
    loadingMetadata ||
    recheck.isPending;
  const failedCurrentAttempt =
    submission.isError &&
    signature !== null &&
    submission.variables?.signature === signature;
  const conflict = failedCurrentAttempt && isIntakeConflict(submission.error);
  const canConfirm = Boolean(
    online &&
    !saving &&
    !typing &&
    !agreementFailure &&
    !recheck.isError &&
    !agreements.isFetching &&
    !conflict &&
    signature,
  );
  const canSubmit = canConfirm && reviewed === signature;
  const set = (name: keyof typeof formDefaults, value: string) => {
    setReviewed(null);
    setForm((previous) => ({ ...previous, [name]: value }));
  };
  return (
    <Dialog
      open
      wide
      onOpenChange={onClose}
      closeDisabled={saving}
      title={t("newSubmission")}
      description={t("newDescription", { company: company.name })}
    >
      <form
        className="stack"
        onSubmit={(event) => {
          event.preventDefault();
          if (canSubmit && payload && signature)
            submission.mutate({ payload, signature });
        }}
      >
        <CustomerInvoiceMetadata
          disabled={saving}
          onLoading={(active) => {
            setLoadingMetadata(active);
            if (active) setReviewed(null);
          }}
          onLoad={(metadata) =>
            setForm({
              number: metadata.number,
              issued: metadata.issued_on,
              due: metadata.due_on,
              total: metadata.total_amount,
              difference: metadata.difference_reason ?? "",
            })
          }
        />
        <Field id={`${id}-number`} label={t("accounting:number")}>
          <input
            value={form.number}
            onChange={(event) => set("number", event.target.value)}
            required
            maxLength={80}
            disabled={saving}
          />
        </Field>
        <div className="form-row">
          <Field id={`${id}-issued`} label={t("accounting:issued")}>
            <input
              type="date"
              value={form.issued}
              onChange={(event) => set("issued", event.target.value)}
              required
              disabled={saving}
            />
          </Field>
          <Field
            id={`${id}-due`}
            label={t("accounting:due")}
            error={dueTooEarly ? t("dateOrderError") : undefined}
          >
            <input
              type="date"
              value={form.due}
              min={issuedValid ? form.issued : undefined}
              onChange={(event) => set("due", event.target.value)}
              required
              disabled={saving}
            />
          </Field>
        </div>
        <Field
          id={`${id}-total`}
          label={t("accounting:total")}
          hint={t("amountHint")}
          error={
            form.total.trim() && !total.success ? t("amountError") : undefined
          }
        >
          <input
            inputMode="decimal"
            value={form.total}
            onChange={(event) => set("total", event.target.value)}
            required
            disabled={saving}
          />
        </Field>
        <Field id={`${id}-agreement-search`} label={t("findAgreement")}>
          <input
            type="search"
            maxLength={100}
            value={agreementSearch}
            onChange={(event) => setAgreementSearch(event.target.value)}
            disabled={saving}
          />
        </Field>
        <fieldset className="accounting-claims" disabled={saving}>
          <legend>{t("agreements")}</legend>
          {(typing || agreements.isPending) && online && <Loading />}
          {agreementFailure && (
            <ErrorState retry={() => void agreements.refetch()} />
          )}
          {!typing && agreements.isSuccess && !available.size && (
            <p>{t(search ? "noMatchingAgreements" : "noCandidates")}</p>
          )}
          {visibleAgreements.map((item) => {
            const selected = chosenKeys.has(item.claim_id);
            return (
              <label className="accounting-pick" key={item.claim_id}>
                <input
                  type="checkbox"
                  checked={selected}
                  disabled={
                    !selected &&
                    (chosenIds.length >= 50 ||
                      Boolean(first && first.currency !== item.currency))
                  }
                  onChange={(event) => {
                    const checked = event.currentTarget.checked;
                    setReviewed(null);
                    setSelection((previous) =>
                      checked
                        ? [...previous, item]
                        : previous.filter(
                            ({ claim_id }) => claim_id !== item.claim_id,
                          ),
                    );
                  }}
                />
                <span>
                  {item.title}
                  <small>
                    <Amount
                      value={item.accepted_charge}
                      currency={item.currency}
                    />
                  </small>
                </span>
              </label>
            );
          })}
          {!typing && !agreementFailure && agreements.hasNextPage && (
            <Button
              type="button"
              variant="secondary"
              disabled={!online || agreements.isFetching}
              onClick={() => void agreements.fetchNextPage()}
            >
              {t(retryNext ? "retryMoreAgreements" : "moreAgreements")}
            </Button>
          )}
        </fieldset>
        {staleSelection && (
          <div className="stack">
            <Notice kind="error">{t("staleAgreements")}</Notice>
            <div className="page-actions">
              <Button
                type="button"
                variant="secondary"
                disabled={saving}
                onClick={() => {
                  setReviewed(null);
                  setSelection(chosen);
                  setUnavailable([]);
                }}
              >
                {t("removeStaleAgreements")}
              </Button>
            </div>
          </div>
        )}
        {first && (
          <p>
            {t("accounting:accepted")}{" "}
            <strong>
              <Amount
                value={accountingAmount(accepted)}
                currency={first.currency}
              />
            </strong>
          </p>
        )}
        <Field
          id={`${id}-difference`}
          label={t("accounting:difference")}
          hint={t(
            differenceRequired
              ? "differenceRequired"
              : "accounting:differenceHint",
          )}
        >
          <textarea
            value={form.difference}
            maxLength={1000}
            onChange={(event) => set("difference", event.target.value)}
            disabled={saving}
          />
        </Field>
        <Field id={`${id}-file`} label={t("pdf")}>
          <input
            type="file"
            accept="application/pdf,.pdf"
            disabled={saving || !online}
            onChange={(event) => {
              const file = event.target.files?.[0];
              event.target.value = "";
              if (!file) return;
              setReviewed(null);
              upload.mutate({ file, clientId: crypto.randomUUID() });
            }}
          />
        </Field>
        {upload.isPending && <Loading />}
        {document && <p>{document.original_name}</p>}
        {upload.isError && <Notice kind="error">{t("invalidPdf")}</Notice>}
        {upload.isError && upload.variables && (
          <div className="page-actions">
            <Button
              type="button"
              variant="secondary"
              disabled={!online}
              onClick={() => {
                if (upload.variables) upload.mutate(upload.variables);
              }}
            >
              {t("retryPdf")}
            </Button>
            {verifiedPdf && (
              <Button
                type="button"
                variant="secondary"
                onClick={() => {
                  setReviewed(null);
                  upload.reset();
                }}
              >
                {t("reusePdf")}
              </Button>
            )}
          </div>
        )}
        <label className="accounting-pick accounting-review">
          <input
            type="checkbox"
            checked={signature !== null && reviewed === signature}
            disabled={!canConfirm}
            onChange={(event) =>
              setReviewed(event.target.checked ? signature : null)
            }
          />
          <span>{t("accounting:confirmDocument")}</span>
        </label>
        {!online && <Notice kind="error">{t("accounting:offline")}</Notice>}
        {failedCurrentAttempt && (
          <Notice kind="error">
            {t(conflict ? "submissionConflict" : "submissionError")}
          </Notice>
        )}
        {recheck.isError && (
          <Notice kind="error">{t("agreementRefreshFailed")}</Notice>
        )}
        <div className="page-actions">
          {conflict && (
            <Button
              type="button"
              variant="secondary"
              disabled={!online || saving || agreements.isFetching}
              onClick={() =>
                recheck.mutate(chosenIds, {
                  onSuccess() {
                    submission.reset();
                    void agreements.refetch();
                  },
                })
              }
            >
              {t("refreshAgreements")}
            </Button>
          )}
          <Button type="submit" disabled={!canSubmit}>
            {t("submit")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

function CompanyIntakeWorkspace({
  session,
  sessionKey,
}: {
  session: Session;
  sessionKey: string;
}) {
  const { t } = useTranslation("companyInvoiceIntake");
  const online = useOnline();
  const id = useId();
  const [selected, setSelected] = useState("");
  const [formOpen, setFormOpen] = useState(false);
  const [savedCompany, setSavedCompany] = useState<string | null>(null);
  const companies = useQuery({
    queryKey: [...intakeKeys(session.user.id), sessionKey, "memberships"],
    queryFn: ({ signal }) => intakeCompanies(session, signal),
    enabled: online,
    retry: false,
  });
  const company = companies.isSuccess
    ? (companies.data.find(({ id }) => id === selected) ??
      (companies.data.length === 1 ? companies.data[0] : undefined))
    : undefined;
  const history = useIntakePages(
    session,
    sessionKey,
    company?.id,
    null,
    online,
  );
  if (!online) return null;
  return (
    <section
      id="company-invoice-intake"
      className="accounting-panel stack"
      aria-labelledby={id}
    >
      <div>
        <h2 id={id}>{t("submissions")}</h2>
        <p>{t("submitBasis")}</p>
      </div>
      {companies.isPending && <Loading />}
      {companies.isError && (
        <ErrorState retry={() => void companies.refetch()} />
      )}
      {companies.isSuccess && companies.data.length === 0 && (
        <p className="accounting-hint">{t("noCompanies")}</p>
      )}
      {companies.isSuccess && companies.data.length > 1 && (
        <Field id={`${id}-company`} label={t("company")}>
          <select
            value={company?.id ?? ""}
            onChange={(event) => {
              setFormOpen(false);
              setSelected(event.target.value);
            }}
          >
            <option value="">{t("chooseCompany")}</option>
            {companies.data.map((item) => (
              <option key={item.id} value={item.id}>
                {item.name}
              </option>
            ))}
          </select>
        </Field>
      )}
      {company && (
        <>
          <div className="page-actions">
            <Button
              type="button"
              onClick={() => {
                setSavedCompany(null);
                setFormOpen(true);
              }}
            >
              <Plus size={16} aria-hidden="true" /> {t("newSubmission")}
            </Button>
          </div>
          {savedCompany === company.id && <Notice>{t("submitted")}</Notice>}
          <InvoiceIntakeList
            key={`history:${company.id}`}
            history={history}
            session={session}
          />
          {formOpen && (
            <SubmissionDialog
              key={`submission:${company.id}`}
              company={company}
              session={session}
              sessionKey={sessionKey}
              onClose={() => setFormOpen(false)}
              onSubmitted={() => {
                setSavedCompany(company.id);
                setFormOpen(false);
              }}
            />
          )}
        </>
      )}
    </section>
  );
}

export function CompanyInvoiceIntake() {
  const { session, key } = useIntakeSession();
  return session ? (
    <CompanyIntakeWorkspace key={key} session={session} sessionKey={key} />
  ) : null;
}

function ReviewDialog({
  row,
  session,
  onClose,
  onRefresh,
  onDecision,
}: {
  row: IntakeRow;
  session: Session;
  onClose: () => void;
  onRefresh: () => void;
  onDecision: (row: IntakeRow) => void;
}) {
  const { t } = useTranslation(["companyInvoiceIntake", "accounting"]);
  const online = useOnline();
  const id = useId();
  const key = useRequestKey();
  const [reason, setReason] = useState("");
  const [confirmed, setConfirmed] = useState(false);
  const review = useMutation({
    gcTime: 0,
    retry: false,
    networkMode: "always",
    mutationFn: (decision: IntakeDecision) => {
      const note = reason.trim();
      if (decision === "approve" && (!confirmed || !row.document_version_id))
        throw new Error("intake_unreviewed");
      if (
        (decision === "reject" || row.total_amount !== row.accepted_amount) &&
        note.length < 5
      )
        throw new Error("intake_review_reason");
      return decideInvoiceIntake(
        session,
        row,
        decision,
        note,
        key.forInput(JSON.stringify([row.id, row.version, decision, note])),
      );
    },
    onSuccess: onDecision,
  });
  const blocked = !online || review.isPending;
  const stale = isIntakeConflict(review.error);
  return (
    <Dialog
      open
      wide
      onOpenChange={onClose}
      closeDisabled={review.isPending}
      title={t("reviewInvoice", { number: row.number })}
      description={t("reviewDescription", {
        number: row.number,
        company: row.organisation_name,
      })}
    >
      <div className="stack">
        <InvoiceDetails row={row} />
        {row.agreements.length ? (
          <details>
            <summary>
              {t("reviewAgreements", { count: row.agreements.length })}
            </summary>
            <ul className="accounting-credit-notes">
              {row.agreements.map((agreement) => (
                <li key={agreement.claim_id}>
                  {agreement.title} ·{" "}
                  <Amount
                    value={agreement.accepted_charge}
                    currency={row.currency}
                  />
                </li>
              ))}
            </ul>
          </details>
        ) : null}
        <div>
          {row.document_id && row.document_version_id && row.pdf_name && (
            <p className="accounting-hint">{row.pdf_name}</p>
          )}
          <InvoiceEvidence row={row} session={session} />
        </div>
        <label className="accounting-pick accounting-review">
          <input
            type="checkbox"
            checked={confirmed}
            disabled={blocked || !row.document_version_id}
            onChange={(event) => setConfirmed(event.target.checked)}
          />
          <span>{t("reviewConfirmation")}</span>
        </label>
        <Field id={`${id}-reason`} label={t("reason")} hint={t("reasonHint")}>
          <textarea
            value={reason}
            onChange={(event) => setReason(event.target.value)}
            maxLength={1000}
            disabled={blocked}
          />
        </Field>
        {review.isError && (
          <Notice kind="error">{t(stale ? "changed" : "reviewError")}</Notice>
        )}
        <div className="page-actions">
          {stale && (
            <Button
              type="button"
              variant="secondary"
              disabled={blocked}
              onClick={onRefresh}
            >
              {t("refreshSubmissions")}
            </Button>
          )}
          <Button
            type="button"
            disabled={
              blocked ||
              stale ||
              !confirmed ||
              (row.total_amount !== row.accepted_amount &&
                reason.trim().length < 5)
            }
            onClick={() => review.mutate("approve")}
          >
            {t("approve")}
          </Button>
          <Button
            type="button"
            variant="secondary"
            disabled={blocked || stale || reason.trim().length < 5}
            onClick={() => review.mutate("reject")}
          >
            {t("reject")}
          </Button>
        </div>
      </div>
    </Dialog>
  );
}

function InvoiceReviewWorkspace({
  session,
  sessionKey,
}: {
  session: Session;
  sessionKey: string;
}) {
  const { t } = useTranslation(["companyInvoiceIntake", "accounting"]);
  const online = useOnline();
  const id = useId();
  const client = useQueryClient();
  const [status, setStatus] = useState<IntakeStatus | null>("pending");
  const [selected, setSelected] = useState<IntakeRow | null>(null);
  const [decision, setDecision] = useState<IntakeStatus | null>(null);
  const access = useQuery({
    queryKey: [...intakeKeys(session.user.id), sessionKey, "review-access"],
    queryFn: ({ signal }) => intakeReviewAccess(session, signal),
    enabled: online,
    retry: false,
  });
  const allowed =
    access.isSuccess && access.data.can_review_company_invoice_intakes;
  const history = useIntakePages(
    session,
    sessionKey,
    null,
    status,
    online && allowed,
  );
  const selectionCurrent =
    selected &&
    !history.failed &&
    history.items.some(
      (row) =>
        row.id === selected.id &&
        row.version === selected.version &&
        row.status === "pending",
    );
  // Ordinary dismissal preserves the loaded cursor pages without replaying them.
  const refresh = () => {
    setSelected(null);
    void history.query.refetch({ cancelRefetch: false });
  };
  function recordDecision(receipt: IntakeRow) {
    setDecision(receipt.status);
    setSelected(null);
    const state = client.getQueryState(history.queryKey);
    if (state?.status === "success" && state.fetchStatus === "idle") {
      // The confirmed row keeps its submitted-at cursor even when the status filter removes it.
      client.setQueryData<NonNullable<typeof history.query.data>>(
        history.queryKey,
        (previous) =>
          previous && {
            ...previous,
            pages: previous.pages.map((page) => ({
              ...page,
              items: page.items.flatMap((row) => {
                if (row.id !== receipt.id || row.version > receipt.version)
                  return [row];
                return status === null || status === receipt.status
                  ? [receipt]
                  : [];
              }),
            })),
          },
      );
    } else {
      // An in-flight page might predate the decision. Re-read only the current queue.
      void client.invalidateQueries({
        queryKey: history.queryKey,
        exact: true,
      });
    }
    void client.invalidateQueries({
      queryKey: intakeKeys(session.user.id),
      type: "inactive",
      refetchType: "none",
    });
    if (receipt.status === "approved")
      void client.invalidateQueries({
        queryKey: accountingKeys.all(session.user.id),
      });
  }
  return (
    <>
      <PageHeading title={t("reviewTitle")} description={t("reviewBasis")} />
      {!online && <Notice kind="error">{t("accounting:offline")}</Notice>}
      {online && access.isPending && <Loading />}
      {online && access.isError && (
        <ErrorState retry={() => void access.refetch()} />
      )}
      {online && access.isSuccess && !allowed && (
        <Notice kind="error">{t("reviewUnavailable")}</Notice>
      )}
      {online && allowed && (
        <section
          id="company-invoice-review"
          className="accounting-panel stack"
          aria-label={t("submissions")}
        >
          <div className="accounting-toolbar">
            <label htmlFor={`${id}-status`} className="accounting-source-label">
              {t("status")}
            </label>
            <select
              id={`${id}-status`}
              value={status ?? ""}
              onChange={(event) => {
                setSelected(null);
                setStatus((event.target.value || null) as IntakeStatus | null);
              }}
            >
              <option value="">{t("all")}</option>
              {intakeStatuses.map((value) => (
                <option value={value} key={value}>
                  {t(value)}
                </option>
              ))}
            </select>
            <div className="accounting-toolbar-actions">
              <Button
                type="button"
                variant="secondary"
                disabled={history.query.isFetching}
                onClick={refresh}
              >
                {t("refreshSubmissions")}
              </Button>
            </div>
          </div>
          {decision && (
            <Notice>
              {t(decision === "approved" ? "approvedNotice" : "rejectedNotice")}
            </Notice>
          )}
          <InvoiceIntakeList
            key={status ?? "all"}
            history={history}
            session={session}
            onReview={setSelected}
          />
          {selected && history.query.isSuccess && !selectionCurrent && (
            <Notice kind="error">{t("changed")}</Notice>
          )}
          {selected && selectionCurrent && (
            <ReviewDialog
              key={`${selected.id}:${selected.version}`}
              session={session}
              row={selected}
              onClose={() => setSelected(null)}
              onRefresh={refresh}
              onDecision={recordDecision}
            />
          )}
        </section>
      )}
    </>
  );
}

/** Dedicated navigation entry for a scoped reviewer without the general accounting register. */
export function CompanyInvoiceReviewPage() {
  const { session, key } = useIntakeSession();
  return session ? (
    <InvoiceReviewWorkspace key={key} session={session} sessionKey={key} />
  ) : null;
}
