/**
 * Fees, claim-derived invoices, review and individual payment records. Amounts/references follow
 * confirmed server rows; payment reversals require their own auditable action.
 */
import { FinanceRows } from "./finance-rows";
import { currencyCodes, type CurrencyCode } from "../../lib/currencies.ts";
import { useRequestKey } from "../../lib/request-key";
import { useDeadlineClock } from "../../lib/deadline-clock";
import {
  lazy,
  memo,
  Suspense,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { useForm, useWatch } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { z } from "zod";
import { DateTime } from "luxon";
import {
  type QueryClient,
  useInfiniteQuery,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link, useLocation, useSearchParams } from "react-router-dom";
import { financeRoots } from "../../app/finance-access";
import { matchesFinanceReport } from "../analytics/report-cache";
import { canRetryNextPage } from "../../lib/paged-read";
import { readFailure, retryRead } from "../../lib/database-errors";
import { mergeCursorItems } from "../../lib/cursor-rows";
import { requireExportSession } from "../auth/export-session";
import { invoiceHistoryFiltersSchema } from "../developer-api/commercial-records-contract";
import {
  AlertCircle,
  BadgeCheck,
  Banknote,
  CheckCircle2,
  Clock3,
  Download,
  FileText,
  Plus,
  Receipt,
  Wallet,
} from "lucide-react";
import { useAuth } from "../auth/auth-context";
import { sessionCacheBoundary } from "../auth/session-cache-boundary";
import { hasTeachingRole } from "../auth/internal-capabilities";
import { type PortalDocument, saveDownload } from "../files/api";
import { profileQuery, userRolesQuery } from "../../lib/queries";
import { db } from "../../lib/supabase";
import { dateTime, formatUtcDate, money, zonedInstant } from "../../lib/dates";
import { requireOnline, useOnline } from "../../lib/online";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { ResultFilter } from "../../components/result-filter";
import {
  ErrorState,
  Field,
  Loading,
  Notice,
  NextPageError,
  PageHeading,
} from "../../components/common";
import {
  collectInvoiceHistory,
  filterInvoices,
  completeInvoiceOverview,
  commercialAccessQuery,
  commercialKeys,
  downloadCsv,
  earningsQuery,
  groupedEarnings,
  invoiceDueState,
  invoicesDueFirst,
  invoiceHistoryQuery,
  invoicePageSize,
  invoiceOverviewQuery,
  invoiceRecordQuery,
  invoiceSeriesRecordsQuery,
  paymentsQuery,
} from "./api";
import type { EarningRecord, InvoicePayment, InvoiceRecord } from "./types";
import { CommercialPdfUpload } from "./pdf-upload";
import { InvoiceReviewQueue, MyInvoiceReviewRequests } from "./invoice-review";
import {
  FinancePendingInvoiceExceptions,
  MyInvoiceExceptions,
} from "./invoice-exception";
import type { InvoiceException } from "./invoice-exception-schema";
import type { InvoiceSeriesRecord } from "./invoice-series-schema";
import { MyInvoiceSeriesCorrections } from "./invoice-series-correction";
import {
  InvoiceSeriesSummary,
  ManageInvoiceSeries,
  MyInvoiceSeries,
} from "./invoice-series";
import { FinanceTrendChart } from "./finance-trend";
import { PersonalConfirmedWork } from "./personal-confirmed-work";
import { FinanceEarningsExport } from "./finance-earnings-export";
import { InvoiceLabels } from "./invoice-labels";
import { RevenuePanel } from "./revenue";
import { CompanyFinanceReviews } from "./company-finance-reviews";
import {
  parseInvoiceAmountCents,
  resolveInvoiceDueDate,
} from "./invoice-submission";
import "./i18n";
import "./platform-i18n";
import "./commercial.css";

const RevenueForecast = lazy(() => import("../analytics/revenue-forecast"));
const ExpensesPanel = lazy(() => import("./expense-panel"));
const AssignmentFinanceAction = lazy(() => import("./assignment-finance"));
const AssignmentFinanceExport = lazy(
  () => import("./assignment-finance-export"),
);

/** Refresh live invoice projections after a confirmed financial mutation. */
async function refreshInvoiceViews(client: QueryClient, actor: string) {
  const [financeFamily] = commercialKeys.finance(actor);
  await client.invalidateQueries({
    predicate: ({ queryKey }) =>
      queryKey[1] === actor &&
      (queryKey[0] === financeFamily ||
        (queryKey[0] === "accounting" && queryKey[2] === "invoices") ||
        matchesFinanceReport(queryKey, "lecturer")),
  });
}

/** Validate form input locally; the server independently enforces permissions, references and business-state constraints. */
const invoiceSchema = z.object({
  number: z.string().trim().min(1).max(80),
  issued: z.string().regex(/^\d{4}-\d{2}-\d{2}$/),
  due: z.union([z.literal(""), z.string().regex(/^\d{4}-\d{2}-\d{2}$/)]),
});

function invoiceReady(row: EarningRecord, now: number) {
  return (
    Number(row.total_amount) > 0 &&
    !row.invoice_review_required &&
    row.invoice_eligible_at !== null &&
    Date.parse(row.invoice_eligible_at) <= now
  );
}

type InvoiceCorrectionSource = Pick<
  InvoiceRecord,
  "id" | "number" | "claim_ids"
>;
type InvoiceSubmissionReceipt = Pick<InvoiceRecord, "id" | "number">;

/** Link a clean invoice PDF version to selected accepted assignments checked by the server. */
function SubmitInvoice({
  actor,
  zone,
  initialClaimId,
  correction,
  exception,
  seriesClaims,
  invoiceNow,
  seriesStatus,
  retrySeries,
  onPending,
  onDone,
}: {
  actor: string;
  zone: string;
  initialClaimId?: string;
  correction?: InvoiceCorrectionSource;
  exception?: InvoiceException | InvoiceSeriesRecord;
  seriesClaims: ReadonlySet<string>;
  invoiceNow: number;
  seriesStatus: "pending" | "error" | "success";
  retrySeries: () => void;
  onPending: (pending: boolean) => void;
  onDone: (receipt: InvoiceSubmissionReceipt) => void;
}) {
  const { t, i18n } = useTranslation("commercial");
  const online = useOnline();
  const client = useQueryClient();
  const earnings = useQuery({
    ...earningsQuery(actor, false),
    enabled: !exception,
  });
  const seriesReady = Boolean(
    exception || seriesStatus === "success" || seriesStatus === "error",
  );
  const series = exception && "kind" in exception ? exception : null;
  const [selection, setSelection] = useState<string[] | null>(null);
  const [document, setDocument] = useState<PortalDocument | null>(null);
  const [invalidDate, setInvalidDate] = useState(false);
  const [submissionError, setSubmissionError] = useState<string | null>(null);
  const [today] = useState(() => DateTime.now().setZone(zone).toISODate()!);
  const retry = useRequestKey();
  const form = useForm<z.infer<typeof invoiceSchema>>({
    resolver: zodResolver(invoiceSchema),
    defaultValues: {
      number: "",
      issued: today,
      due: "",
    },
  });
  const issued = useWatch({ control: form.control, name: "issued" });
  const defaultDue = resolveInvoiceDueDate(issued, "");
  const eligible: EarningRecord[] = [];
  const reviewRequired: EarningRecord[] = [];
  const zeroAmount: EarningRecord[] = [];
  const notReady: EarningRecord[] = [];
  for (const row of earnings.data ?? []) {
    if (
      !seriesReady ||
      row.invoice_id ||
      row.lecturer_id !== actor ||
      seriesClaims.has(row.claim_id)
    )
      continue;
    if (Number(row.total_amount) <= 0) zeroAmount.push(row);
    else if (row.invoice_review_required) reviewRequired.push(row);
    else if (invoiceReady(row, invoiceNow)) eligible.push(row);
    else notReady.push(row);
  }
  // Keep the earlier invoice's claims visible in the review even if some
  // became unavailable. A general claim link remains only a suggestion.
  const selected =
    selection ??
    correction?.claim_ids ??
    (initialClaimId && eligible.some((row) => row.claim_id === initialClaimId)
      ? [initialClaimId]
      : []);
  const selectedIds = new Set(selected);
  const rows = eligible.filter((row) => selectedIds.has(row.claim_id));
  const selectionChanged = rows.length !== selected.length;
  const initialClaimMissing = Boolean(
    !exception &&
    !correction &&
    initialClaimId &&
    seriesReady &&
    !eligible.some((row) => row.claim_id === initialClaimId),
  );
  const currency = exception?.currency ?? rows[0]?.currency;
  const total =
    exception?.amount ??
    rows.reduce(
      (sum, row) => sum + Math.round(Number(row.total_amount) * 100),
      0,
    ) / 100;
  const submit = useMutation({
    networkMode: "always",
    retry: false,
    mutationFn: async (values: z.infer<typeof invoiceSchema>) => {
      requireOnline();
      setInvalidDate(false);
      const due =
        exception?.due_on ?? resolveInvoiceDueDate(values.issued, values.due);
      if (!due) {
        setInvalidDate(true);
        throw new Error("invalid_date");
      }
      if (correction?.number === values.number)
        throw new Error("invoice_correction_same_number");
      if (
        !seriesReady ||
        !document ||
        document.owner_id !== actor ||
        (!exception &&
          (selectionChanged ||
            !rows.length ||
            rows.length > 50 ||
            rows.some((row) => row.currency !== currency)))
      )
        throw new Error("invalid_selection");
      const payload = {
        p_number: values.number,
        p_document_version_id: document.current_version_id,
        p_issued_on: values.issued,
      };
      const routing = series
        ? { p_approval_id: series.id }
        : exception
          ? { p_exception_id: exception.id }
          : { p_claim_ids: selected, p_due_on: due };
      const signature = JSON.stringify({ ...payload, ...routing });
      const retryId = retry.forInput(signature);
      const { data, error } = await db().rpc(
        series
          ? "submit_invoice_series_entry"
          : exception
            ? "submit_exception_invoice"
            : "submit_invoice",
        { ...payload, ...routing, p_client_id: retryId },
      );
      if (error || typeof data !== "string" || !data)
        throw error ?? new Error("unconfirmed");
      return { id: data, number: values.number };
    },
    onSuccess: (receipt) => {
      onDone(receipt);
      void refreshInvoiceViews(client, actor);
    },
    onSettled: () => onPending(false),
    onError: (error) => {
      // PostgREST returns plain error objects as well as transport exceptions.
      const message =
        error &&
        typeof error === "object" &&
        "message" in error &&
        typeof error.message === "string"
          ? error.message
          : "";
      setSubmissionError(
        error &&
          typeof error === "object" &&
          "code" in error &&
          error.code === "PT409"
          ? series
            ? "invoiceSeriesStale"
            : exception
              ? "invoiceExceptionConflict"
              : "invoiceSeriesStale"
          : message === "invoice_correction_same_number" ||
              message.includes("invoices_user_id_number_key")
            ? "invoiceNumberConflict"
            : message.includes("active invoice") ||
                message.includes("one_active_invoice_per_claim")
              ? "invoiceClaimAlreadyInvoiced"
              : message.includes("invoice_review_required")
                ? "invoiceReviewRequired"
                : message.includes("invoice_not_ready")
                  ? "invoiceNotReady"
                  : "failed",
      );
    },
  });
  if (!exception && earnings.isPending) return <Loading />;
  if (!exception && earnings.isError)
    return <ErrorState retry={() => void earnings.refetch()} />;
  return (
    <form
      noValidate
      onSubmit={form.handleSubmit((values) => {
        if (!seriesReady || submit.isPending) return;
        setSubmissionError(null);
        onPending(true);
        submit.mutate(values);
      })}
    >
      {exception ? (
        <p>
          <strong>{exception.title}</strong> ·{" "}
          {t("invoiceExceptionContractVersion", {
            version: exception.contract_version,
          })}
        </p>
      ) : !seriesReady ? (
        !online ? (
          <Notice>{t("translation:offline")}</Notice>
        ) : (
          <Loading />
        )
      ) : (
        <fieldset className="commercial-claim-picker">
          <legend>{t("chooseClaims")}</legend>
          {seriesStatus === "error" && (
            <Notice>
              {t("invoiceSeriesWarning")}{" "}
              <Button
                type="button"
                variant="secondary"
                size="sm"
                disabled={!online}
                onClick={retrySeries}
              >
                {t("invoiceSeriesRetry")}
              </Button>
            </Notice>
          )}
          {initialClaimMissing && (
            <Notice>{t("requestedClaimNotAvailable")}</Notice>
          )}
          <p className="muted commercial-small">
            {t("oneCurrency")} {t("maxClaims")}
          </p>
          {selectionChanged && (
            <Notice>
              {t("invoiceSelectionChanged")}{" "}
              <Button
                type="button"
                variant="secondary"
                disabled={submit.isPending}
                onClick={() => setSelection(rows.map((row) => row.claim_id))}
              >
                {t("invoiceRemoveUnavailable")}
              </Button>
            </Notice>
          )}
          {reviewRequired.map((row) => (
            <p
              className="commercial-small muted"
              key={`review-${row.claim_id}`}
            >
              {row.title}: {t("invoiceReviewRequired")}
            </p>
          ))}
          {zeroAmount.map((row) => (
            <p className="commercial-small muted" key={`zero-${row.claim_id}`}>
              {row.title}: {t("invoiceZeroAmount")}
            </p>
          ))}
          {eligible.length ? (
            eligible.map((row) => (
              <label className="commercial-claim" key={row.claim_id}>
                <input
                  type="checkbox"
                  checked={selectedIds.has(row.claim_id)}
                  disabled={
                    submit.isPending ||
                    (!selectedIds.has(row.claim_id) &&
                      ((Boolean(currency) && row.currency !== currency) ||
                        selected.length >= 50))
                  }
                  onChange={(event) =>
                    setSelection(
                      event.target.checked
                        ? [...selected, row.claim_id]
                        : selected.filter((id) => id !== row.claim_id),
                    )
                  }
                />
                <span>
                  {row.title}
                  <small>
                    {row.customer_name} ·{" "}
                    {dateTime(row.starts_at ?? "", i18n.language, zone)}
                  </small>
                </span>
                <strong>
                  {money(Number(row.total_amount), row.currency, i18n.language)}
                </strong>
              </label>
            ))
          ) : (
            <p>{t("noEligibleClaims")}</p>
          )}
          {notReady.map((row) => (
            <p
              className="commercial-small muted"
              key={`not-ready-${row.claim_id}`}
            >
              {row.title}: {t("invoiceNotReady")}{" "}
              {row.invoice_eligible_at &&
                dateTime(row.invoice_eligible_at, i18n.language, zone)}
            </p>
          ))}
        </fieldset>
      )}
      <Field
        id="invoice-number"
        label={t("invoiceNumber")}
        error={Boolean(form.formState.errors.number)}
      >
        <input
          id="invoice-number"
          {...form.register("number")}
          maxLength={80}
          disabled={submit.isPending}
        />
      </Field>
      <div className="form-row">
        <Field
          id="invoice-issued"
          label={t("issued")}
          error={Boolean(form.formState.errors.issued)}
        >
          <input
            id="invoice-issued"
            type="date"
            {...form.register("issued")}
            disabled={submit.isPending}
          />
        </Field>
        <Field
          id="invoice-due"
          label={t("due")}
          error={Boolean(form.formState.errors.due)}
          hint={
            !exception && defaultDue
              ? t("invoiceDueDefault", {
                  date: formatUtcDate(defaultDue, i18n.language),
                })
              : undefined
          }
        >
          {exception ? (
            <input
              id="invoice-due"
              type="date"
              value={exception.due_on}
              readOnly
            />
          ) : (
            <input
              id="invoice-due"
              type="date"
              {...form.register("due")}
              min={issued}
              disabled={submit.isPending}
            />
          )}
        </Field>
      </div>
      {series ? (
        <InvoiceSeriesSummary entry={series} />
      ) : (
        currency && (
          <p className="commercial-selected-total">
            {exception
              ? t("invoiceExceptionAmount", { currency })
              : t("selectedTotal")}
            <strong>{money(total, currency, i18n.language)}</strong>
          </p>
        )
      )}
      {!exception && (
        <p className="commercial-small muted">{t("invoiceBasis")}</p>
      )}
      <CommercialPdfUpload
        kind="invoice"
        ownerId={actor}
        expectedActor={actor}
        label={t("invoicePdf")}
        onDocument={setDocument}
        disabled={submit.isPending || !seriesReady}
      />
      <div className="form-actions">
        <Button
          disabled={
            !online ||
            !seriesReady ||
            submit.isPending ||
            !document ||
            (!exception && (!rows.length || selectionChanged))
          }
        >
          {t("invoiceSave")}
        </Button>
      </div>
      {submit.isPending && (
        <p role="status" className="muted">
          {t("invoiceSubmitting")}
        </p>
      )}
      {submit.isError && (
        <Notice kind="error">
          {t(
            invalidDate ? "invoiceDateInvalid" : (submissionError ?? "failed"),
          )}
        </Notice>
      )}
    </form>
  );
}

/** Record a reasoned payment reversal as a separate server action. */
function VoidPayment({
  actor,
  payment,
  onDone,
}: {
  actor: string;
  payment: InvoicePayment;
  onDone: () => void;
}) {
  const { t } = useTranslation("commercial");
  const online = useOnline();
  const client = useQueryClient();
  const [reason, setReason] = useState("");
  const save = useMutation({
    mutationFn: async () => {
      requireOnline();
      const { error } = await db().rpc("void_invoice_payment", {
        p_payment_id: payment.id,
        p_reason: reason.trim(),
      });
      if (error) throw error;
    },
    onSuccess: async () => {
      await refreshInvoiceViews(client, actor);
      onDone();
    },
  });
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        save.mutate();
      }}
    >
      <Field id="payment-void-reason" label={t("voidReason")}>
        <textarea
          id="payment-void-reason"
          required
          maxLength={2000}
          value={reason}
          onChange={(event) => setReason(event.target.value)}
          disabled={save.isPending}
        />
      </Field>
      <div className="form-actions">
        <Button disabled={!online || save.isPending || !reason.trim()}>
          {t("voidPayment")}
        </Button>
      </div>
      {save.isError && (
        <Notice kind="error">
          {t(
            save.error.message === "payment_already_voided"
              ? "paymentAlreadyVoided"
              : "code" in save.error && save.error.code === "PT409"
                ? "invoiceSeriesCorrectionLocked"
                : "failed",
          )}
        </Notice>
      )}
    </form>
  );
}

/** Load this invoice's authorized payment history and display reversals transparently. */
function PaymentHistory({
  actor,
  invoice,
  manager,
  zone,
}: {
  actor: string;
  invoice: InvoiceRecord;
  manager: boolean;
  zone: string;
}) {
  const { t, i18n } = useTranslation("commercial");
  const payments = useQuery(paymentsQuery(actor, invoice.id));
  const [voiding, setVoiding] = useState<InvoicePayment | null>(null);
  return (
    <>
      <h3>{t("paymentHistory")}</h3>
      {payments.isPending ? (
        <Loading />
      ) : payments.isError ? (
        <ErrorState retry={() => void payments.refetch()} />
      ) : payments.data.length ? (
        <ul className="commercial-payments">
          {payments.data.map((payment) => (
            <li
              key={payment.id}
              className={payment.voided_at ? "commercial-voided" : ""}
            >
              <div>
                <strong>
                  {money(
                    Number(payment.amount),
                    payment.currency,
                    i18n.language,
                  )}
                </strong>
                <span>{dateTime(payment.paid_at, i18n.language, zone)}</span>
                {payment.reference && <p>{payment.reference}</p>}
                <small>
                  {t("paymentBy", { name: payment.recorded_by_name })}
                </small>
                {payment.voided_at && (
                  <p>
                    {t("voided")} · {payment.void_reason}
                  </p>
                )}
              </div>
              {manager && !payment.voided_at && (
                <Button variant="ghost" onClick={() => setVoiding(payment)}>
                  {t("voidPayment")}
                </Button>
              )}
            </li>
          ))}
        </ul>
      ) : (
        <p className="muted">{t("noPayments")}</p>
      )}
      <Dialog
        open={Boolean(voiding)}
        onOpenChange={(open) => {
          if (!open) setVoiding(null);
        }}
        title={t("voidPayment")}
        description={t("voidHint")}
      >
        {voiding && (
          <VoidPayment
            actor={actor}
            payment={voiding}
            onDone={() => setVoiding(null)}
          />
        )}
      </Dialog>
    </>
  );
}

/** Validate form input locally; the server independently enforces permissions, references and business-state constraints. */
const paymentSchema = z.object({
  amount: z.string().refine((value) => parseInvoiceAmountCents(value) !== null),
  paidAt: z.string().min(1),
  reference: z.string().trim().max(200),
});

/** Validate a payment draft; the server checks the remaining balance and invoice state. */
function RecordPayment({
  actor,
  invoice,
  zone,
  onDone,
}: {
  actor: string;
  invoice: InvoiceRecord;
  zone: string;
  onDone: () => void;
}) {
  const { t, i18n } = useTranslation("commercial");
  const online = useOnline();
  const client = useQueryClient();
  const retry = useRequestKey();
  const [invalid, setInvalid] = useState(false);
  const [today] = useState(() =>
    DateTime.now().setZone(zone).toFormat("yyyy-MM-dd'T'HH:mm"),
  );
  const outstandingCents =
    Math.round(Number(invoice.total_amount) * 100) -
    Math.round(Number(invoice.paid_amount) * 100);
  const outstanding = outstandingCents / 100;
  const form = useForm<z.infer<typeof paymentSchema>>({
    resolver: zodResolver(paymentSchema),
    defaultValues: {
      amount: outstanding.toFixed(2),
      paidAt: today,
      reference: "",
    },
  });
  const save = useMutation({
    mutationFn: async (values: z.infer<typeof paymentSchema>) => {
      requireOnline();
      setInvalid(false);
      const paidAt = zonedInstant(values.paidAt, zone);
      const amountCents = parseInvoiceAmountCents(values.amount);
      if (
        !paidAt ||
        amountCents === null ||
        amountCents <= 0 ||
        amountCents > outstandingCents
      ) {
        setInvalid(true);
        throw new Error("invalid_payment");
      }
      const payload = {
        p_invoice_id: invoice.id,
        p_amount: amountCents / 100,
        p_paid_at: paidAt,
        p_reference: values.reference,
      };
      const signature = JSON.stringify(payload);
      const retryId = retry.forInput(signature);
      const { data, error } = await db().rpc("record_invoice_payment", {
        ...payload,
        p_client_id: retryId,
      });
      if (error || !data) throw error ?? new Error("unconfirmed");
    },
    onSuccess: async () => {
      await refreshInvoiceViews(client, actor);
      onDone();
    },
  });
  return (
    <form
      noValidate
      onSubmit={form.handleSubmit((values) => save.mutate(values))}
    >
      <p>
        {t("outstanding")}:{" "}
        <strong>{money(outstanding, invoice.currency, i18n.language)}</strong>
      </p>
      <Field
        id="payment-amount"
        label={`${t("paymentAmount")} (${invoice.currency})`}
        hint={
          form.formState.errors.amount ? t("paymentAmountFormat") : undefined
        }
        error={Boolean(form.formState.errors.amount)}
      >
        <input
          id="payment-amount"
          inputMode="decimal"
          {...form.register("amount")}
          disabled={save.isPending}
        />
      </Field>
      <Field
        id="payment-date"
        label={`${t("paymentAt")} (${zone})`}
        error={Boolean(form.formState.errors.paidAt)}
      >
        <input
          id="payment-date"
          type="datetime-local"
          {...form.register("paidAt")}
          disabled={save.isPending}
        />
      </Field>
      <Field
        id="payment-reference"
        label={t("reference")}
        error={Boolean(form.formState.errors.reference)}
      >
        <input
          id="payment-reference"
          {...form.register("reference")}
          maxLength={200}
          disabled={save.isPending}
        />
      </Field>
      <div className="form-actions">
        <Button disabled={!online || save.isPending}>{t("paymentSave")}</Button>
      </div>
      {save.isError && (
        <Notice kind="error">
          {t(
            save.error?.message === "payment_already_recorded"
              ? "duplicatePayment"
              : invalid
                ? "paymentInvalid"
                : "failed",
          )}
        </Notice>
      )}
    </form>
  );
}

/** Submit explicit invoice approval/rejection through its business contract. */
function ReviewInvoice({
  actor,
  invoice,
  onDone,
}: {
  actor: string;
  invoice: InvoiceRecord;
  onDone: () => void;
}) {
  const { t } = useTranslation("commercial");
  const online = useOnline();
  const client = useQueryClient();
  const [note, setNote] = useState(invoice.note ?? "");
  const [status, setStatus] = useState<"approved" | "rejected" | "cancelled">(
    "approved",
  );
  const review = useMutation({
    mutationFn: async () => {
      requireOnline();
      const { error } = await db().rpc("review_invoice", {
        p_invoice_id: invoice.id,
        p_status: status,
        p_note: note.trim(),
      });
      if (error) throw error;
    },
    onSuccess: async () => {
      await refreshInvoiceViews(client, actor);
      onDone();
    },
  });
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        review.mutate();
      }}
    >
      <Field id="invoice-review-status" label={t("status")}>
        <select
          id="invoice-review-status"
          value={status}
          onChange={(event) => setStatus(event.target.value as typeof status)}
          disabled={review.isPending}
        >
          <option value="approved">{t("approve")}</option>
          <option value="rejected">{t("reject")}</option>
          <option value="cancelled">{t("cancelInvoice")}</option>
        </select>
      </Field>
      <Field id="invoice-review-note" label={t("reviewNote")}>
        <textarea
          id="invoice-review-note"
          value={note}
          onChange={(event) => setNote(event.target.value)}
          maxLength={2000}
          disabled={review.isPending}
        />
      </Field>
      <div className="form-actions">
        <Button disabled={!online || review.isPending}>
          {t(
            status === "approved"
              ? "approve"
              : status === "rejected"
                ? "reject"
                : "cancelInvoice",
          )}
        </Button>
      </div>
      {review.isError && <Notice kind="error">{t("failed")}</Notice>}
    </form>
  );
}

/** Combine the confirmed invoice, exact PDF version, review state and applicable payment actions. */
const InvoiceCard = memo(function InvoiceCard({
  actor,
  invoice,
  manager,
  zone,
  today,
  series,
  onResubmit,
}: {
  actor: string;
  invoice: InvoiceRecord;
  manager: boolean;
  zone: string;
  today: string;
  series?: InvoiceSeriesRecord;
  onResubmit?: (invoice: InvoiceRecord) => void;
}) {
  const { t, i18n } = useTranslation("commercial");
  const online = useOnline();
  const [reviewing, setReviewing] = useState(false);
  const [paying, setPaying] = useState(false);
  const [showHistory, setShowHistory] = useState(false);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const dueState = invoiceDueState(invoice, today);
  const fullyCredited =
    series && invoice.status === "paid" && Number(invoice.total_amount) === 0;
  const dueStateText = {
    early: "invoiceEarly",
    half_term: "invoiceHalfTerm",
    due_soon: "invoiceDueSoon",
    overdue: "invoiceOverdue",
    paid: "invoicePaidStatus",
    inactive: "",
  }[dueState];
  const DueIcon =
    dueState === "overdue"
      ? AlertCircle
      : dueState === "paid"
        ? BadgeCheck
        : dueState === "early"
          ? CheckCircle2
          : Clock3;
  const outstanding = Math.max(
    0,
    Number(invoice.total_amount) - Number(invoice.paid_amount),
  );
  const date = (value: string) =>
    DateTime.fromISO(value)
      .setLocale(i18n.language)
      .toLocaleString(DateTime.DATE_MED);
  return (
    <article className="panel commercial-invoice-card">
      <div className="commercial-card-heading">
        <span className="commercial-document-icon" aria-hidden="true">
          <Receipt size={23} />
        </span>
        <div>
          <span className="eyebrow">{t("invoiceNumber")}</span>
          <h3>{invoice.number}</h3>
          {manager && <p>{invoice.user_name}</p>}
        </div>
        <span className={`badge commercial-status-${invoice.status}`}>
          {t(fullyCredited ? "invoiceSeriesFullyCredited" : invoice.status)}
        </span>
      </div>
      <dl className="commercial-facts">
        <dt>{t("issued")}</dt>
        <dd>{date(invoice.issued_on)}</dd>
        <dt>{t("due")}</dt>
        <dd>{date(invoice.due_on)}</dd>
        <dt>{t("total")}</dt>
        <dd>
          <strong>
            {money(
              Number(invoice.total_amount),
              invoice.currency,
              i18n.language,
            )}
          </strong>
        </dd>
        <dt>{t("received")}</dt>
        <dd>
          {money(Number(invoice.paid_amount), invoice.currency, i18n.language)}
        </dd>
      </dl>
      {dueState !== "inactive" && !fullyCredited && (
        <p
          className={`invoice-due-status invoice-due-${dueState}`}
          role="status"
        >
          <DueIcon size={16} aria-hidden="true" />
          <strong>{t(dueStateText)}</strong>
          {outstanding > 0 && (
            <span>
              {t("invoiceOutstanding")}:{" "}
              {money(outstanding, invoice.currency, i18n.language)}
            </span>
          )}
        </p>
      )}
      {series && <InvoiceSeriesSummary entry={series} />}
      {invoice.note && <p className="commercial-note">{invoice.note}</p>}
      <InvoiceLabels
        actor={actor}
        invoice={invoice}
        canEdit={manager || invoice.user_id === actor}
      />
      <div className="form-actions">
        {onResubmit &&
          !series &&
          invoice.user_id === actor &&
          (invoice.status === "rejected" || invoice.status === "cancelled") &&
          invoice.claim_ids.length > 0 && (
            <Button disabled={!online} onClick={() => onResubmit(invoice)}>
              {t("resubmitInvoice")}
            </Button>
          )}
        <Button
          variant="secondary"
          disabled={!online || busy}
          onClick={async () => {
            setBusy(true);
            setFailed(false);
            try {
              await saveDownload(
                invoice.document_id,
                `${invoice.number}.pdf`,
                invoice.document_version_id,
              );
            } catch {
              setFailed(true);
            } finally {
              setBusy(false);
            }
          }}
        >
          <Download size={16} />
          {t("download")}
        </Button>
        {manager &&
          (invoice.status !== "paid" ||
            (series && Number(invoice.total_amount) === 0)) && (
            <Button
              variant="secondary"
              disabled={!online}
              onClick={() => setReviewing(true)}
            >
              {t("review")}
            </Button>
          )}
        {manager &&
          invoice.status === "approved" &&
          Number(invoice.total_amount) > 0 && (
            <Button disabled={!online} onClick={() => setPaying(true)}>
              <Banknote size={16} />
              {t("payment")}
            </Button>
          )}
        <Button
          variant="ghost"
          onClick={() => setShowHistory((current) => !current)}
          aria-expanded={showHistory}
        >
          {t("paymentHistory")}
        </Button>
      </div>
      {failed && <Notice kind="error">{t("failed")}</Notice>}
      {showHistory && (
        <PaymentHistory
          actor={actor}
          invoice={invoice}
          manager={manager}
          zone={zone}
        />
      )}
      <Dialog
        open={reviewing}
        onOpenChange={setReviewing}
        title={t("review")}
        description={t("reviewHint")}
      >
        {reviewing && (
          <ReviewInvoice
            actor={actor}
            invoice={invoice}
            onDone={() => setReviewing(false)}
          />
        )}
      </Dialog>
      <Dialog
        open={paying}
        onOpenChange={setPaying}
        title={t("payment")}
        description={t("paymentHint")}
      >
        {paying && (
          <RecordPayment
            actor={actor}
            invoice={invoice}
            zone={zone}
            onDone={() => setPaying(false)}
          />
        )}
      </Dialog>
    </article>
  );
});

/** Render authorized fee records with original currency and confirmed billing state. */
function EarningsTable({
  rows,
  actor,
  manager,
  zone,
  manageSeries,
  invoiceAction,
}: {
  rows: EarningRecord[];
  actor: string;
  manager: boolean;
  zone: string;
  manageSeries?: (row: EarningRecord) => void;
  invoiceAction?: (row: EarningRecord) => React.ReactNode;
}) {
  const { t, i18n } = useTranslation("commercial");
  return (
    <FinanceRows label={t("earnings")} total={rows.length}>
      {(shown) => (
        <table className="commercial-table">
          <thead>
            <tr>
              <th>{t("assignment")}</th>
              {manager && <th>{t("lecturer")}</th>}
              <th>{t("dates")}</th>
              <th>{t("total")}</th>
              <th>{t("status")}</th>
            </tr>
          </thead>
          <tbody>
            {rows.slice(0, shown).map((row) => (
              <tr key={row.claim_id}>
                <td>
                  <strong>{row.title}</strong>
                  <small>{row.customer_name}</small>
                  {invoiceAction?.(row)}
                  <div className="form-actions">
                    <Button asChild size="sm" variant="secondary">
                      <Link to={`/jobs/${encodeURIComponent(row.job_id)}`}>
                        {t("openFinanceAssignment")}
                      </Link>
                    </Button>
                    <Suspense fallback={null}>
                      <AssignmentFinanceAction
                        actor={actor}
                        claimId={row.claim_id}
                        title={row.title}
                        manager={manager}
                      />
                    </Suspense>
                  </div>
                  {manageSeries && (
                    <Button
                      size="sm"
                      variant="secondary"
                      type="button"
                      onClick={() => manageSeries(row)}
                    >
                      {t("invoiceSeriesManage")}
                    </Button>
                  )}
                </td>
                {manager && <td>{row.lecturer_name}</td>}
                <td>
                  {dateTime(row.starts_at ?? "", i18n.language, zone)}
                  <small>
                    {dateTime(row.ends_at ?? "", i18n.language, zone)}
                  </small>
                </td>
                <td>
                  {money(Number(row.total_amount), row.currency, i18n.language)}
                </td>
                <td>
                  <span className={`badge commercial-status-${row.stage}`}>
                    {row.stage === "review"
                      ? t("invoiceReviewStage")
                      : t(row.stage)}
                  </span>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </FinanceRows>
  );
}

const financeInvoiceExportFilters = invoiceHistoryFiltersSchema.extend({
  actor: z.string(),
  scope: z.enum(["personal", "staff"]),
});

/** Combine permissions, fees, invoices, export and payment actions for the current actor. */
export function FinancePage({
  scope = "personal",
  exportsOnly = false,
}: { scope?: "personal" | "staff"; exportsOnly?: boolean } = {}) {
  const { t, i18n } = useTranslation("commercial");
  const platformText = useTranslation("platform").t;
  const { session } = useAuth();
  const [searchParams, setSearchParams] = useSearchParams();
  const { state: navigationState } = useLocation();
  const requestedClaimId = exportsOnly
    ? undefined
    : (searchParams.get("claim") ?? undefined);
  const requestedInvoice =
    !exportsOnly && searchParams.get("invoice") === "new";
  const clearInvoiceLink = () => {
    if (!searchParams.has("claim") && !requestedInvoice) return;
    const next = new URLSearchParams(searchParams);
    next.delete("claim");
    if (requestedInvoice) next.delete("invoice");
    setSearchParams(next, { replace: true });
  };
  const actor = session!.user.id;
  const online = useOnline();
  const access = useQuery(commercialAccessQuery(actor));
  const personal = scope === "personal";
  const roles = useQuery({ ...userRolesQuery(actor), enabled: personal });
  const teaching = personal && roles.isSuccess && hasTeachingRole(roles.data);
  const canSubmit =
    teaching && access.isSuccess && access.data.can_submit_invoice;
  const profile = useQuery(profileQuery(actor));
  const manager =
    scope === "staff" && access.isSuccess && access.data.can_manage_finance;
  const linkedReviewRequest =
    manager && !exportsOnly
      ? z
          .uuid()
          .safeParse(searchParams.get("reviewRequest"))
          .data?.toLowerCase()
      : undefined;
  const linkedReviewInvoice =
    manager && !linkedReviewRequest && !exportsOnly
      ? z
          .uuid()
          .safeParse(searchParams.get("reviewInvoice"))
          .data?.toLowerCase()
      : undefined;
  const linkedOwnInvoice =
    teaching && access.isSuccess && !exportsOnly
      ? z.uuid().safeParse(searchParams.get("invoice")).data?.toLowerCase()
      : undefined;
  const linkedInvoice = linkedReviewInvoice ?? linkedOwnInvoice;
  const linkedRecord = Boolean(linkedReviewRequest || linkedInvoice);
  const boundary = sessionCacheBoundary(session?.access_token);
  const mayRead = access.isSuccess && (manager || teaching);
  const linkedSeriesId =
    manager && !exportsOnly && !linkedRecord
      ? z.uuid().safeParse(searchParams.get("series")).data?.toLowerCase()
      : undefined;
  const focused = linkedRecord || Boolean(linkedSeriesId);
  const effectiveAll = manager;
  const earnings = useQuery({
    ...earningsQuery(actor, effectiveAll),
    enabled: mayRead && !focused && !exportsOnly,
  });
  const exactSeries = useQuery({
    ...earningsQuery(actor, true, linkedSeriesId ?? ""),
    enabled: online && Boolean(linkedSeriesId),
  });
  const exactInvoice = useQuery({
    ...invoiceRecordQuery(actor, effectiveAll, linkedInvoice ?? ""),
    enabled: mayRead && Boolean(linkedInvoice),
  });
  const [openedInvoiceForm, setSubmitting] = useState(false);
  const [invoiceBusy, setInvoiceBusy] = useState(false);
  const [invoiceCorrection, setInvoiceCorrection] =
    useState<InvoiceCorrectionSource | null>(null);
  const [invoiceReceipt, setInvoiceReceipt] =
    useState<InvoiceSubmissionReceipt | null>(null);
  const [selectedException, setSelectedException] = useState<
    InvoiceException | InvoiceSeriesRecord | null
  >(null);
  const prepareCorrection = useCallback(
    (invoice: InvoiceRecord) => {
      setSelectedException(null);
      setInvoiceCorrection({
        id: invoice.id,
        number: invoice.number,
        claim_ids: invoice.claim_ids,
      });
      setSubmitting(true);
    },
    [setSelectedException, setInvoiceCorrection, setSubmitting],
  );
  const [manageSeries, setManageSeries] = useState<EarningRecord | null>(null);
  const seriesDialog = manager && manageSeries;
  const closeSeries = () => {
    setManageSeries(null);
    if (searchParams.has("series")) {
      const next = new URLSearchParams(searchParams);
      next.delete("series");
      setSearchParams(next, { replace: true });
    }
  };
  const seriesRecords = useQuery({
    ...invoiceSeriesRecordsQuery(actor, effectiveAll),
    retry: retryRead,
    enabled:
      online &&
      !linkedReviewRequest &&
      !linkedSeriesId &&
      (manager || canSubmit),
  });
  const seriesEntries = useMemo(
    () => seriesRecords.data ?? [],
    [seriesRecords.data],
  );
  const { seriesClaims, seriesByInvoice } = useMemo(() => {
    return {
      seriesClaims: new Set(seriesEntries.map((entry) => entry.claim_id)),
      seriesByInvoice: new Map(
        seriesEntries.map((entry) => [entry.invoice_id, entry]),
      ),
    };
  }, [seriesEntries]);
  const [invoiceClock, setInvoiceClock] = useState(Date.now);
  const invoiceNow = Math.max(invoiceClock, earnings.dataUpdatedAt);
  const nextInvoiceAt = useMemo(() => {
    let next = Infinity;
    if (!canSubmit || !earnings.isSuccess) return next;
    for (const row of earnings.data) {
      if (
        row.lecturer_id !== actor ||
        row.invoice_id ||
        row.invoice_review_required ||
        Number(row.total_amount) <= 0 ||
        !row.invoice_eligible_at ||
        seriesClaims.has(row.claim_id)
      )
        continue;
      const eligibleAt = Date.parse(row.invoice_eligible_at);
      if (eligibleAt > invoiceNow && eligibleAt < next) next = eligibleAt;
    }
    return next;
  }, [
    actor,
    canSubmit,
    earnings.data,
    earnings.isSuccess,
    invoiceNow,
    seriesClaims,
  ]);
  useDeadlineClock(nextInvoiceAt, setInvoiceClock);
  const selectedSeries =
    selectedException && "kind" in selectedException ? selectedException : null;
  const requestedClaim =
    canSubmit && requestedClaimId && earnings.isSuccess
      ? earnings.data.find(
          (row) =>
            row.claim_id === requestedClaimId && row.lecturer_id === actor,
        )
      : undefined;
  const requestedClaimBlocked =
    requestedClaim &&
    (requestedClaim.invoice_id
      ? ("invoiced" as const)
      : seriesClaims.has(requestedClaim.claim_id)
        ? ("series" as const)
        : Number(requestedClaim.total_amount) <= 0
          ? ("zero" as const)
          : requestedClaim.invoice_review_required
            ? ("review" as const)
            : !invoiceReady(requestedClaim, invoiceNow)
              ? ("upcoming" as const)
              : null);
  const submitting = Boolean(
    canSubmit &&
    (openedInvoiceForm ||
      requestedInvoice ||
      (requestedClaimId &&
        !requestedClaimBlocked &&
        (earnings.isSuccess || earnings.isError))),
  );
  const requestedFilters =
    financeInvoiceExportFilters.safeParse(navigationState);
  const initialInvoiceFilters =
    exportsOnly &&
    requestedFilters.success &&
    requestedFilters.data.actor === actor &&
    requestedFilters.data.scope === scope
      ? requestedFilters.data
      : undefined;
  const [invoiceSearch, setInvoiceSearch] = useState(
    initialInvoiceFilters?.search ?? "",
  );
  const [invoiceStatus, setInvoiceStatus] = useState(
    initialInvoiceFilters?.status ?? "",
  );
  const [invoiceCurrency, setInvoiceCurrency] = useState(
    initialInvoiceFilters?.currency ?? "",
  );
  const [invoiceLabel, setInvoiceLabel] = useState(
    initialInvoiceFilters?.label ?? "",
  );
  const invoiceSearchField = useRef<HTMLInputElement>(null);
  const zone = profile.data?.time_zone ?? "Europe/Berlin";
  const today = DateTime.now().setZone(zone).toISODate()!;
  const language = i18n.language;
  const normalizedSearch = invoiceSearch.trim();
  // Keep the authorised snapshot subscribed while local filters are active.
  // Never reuse another actor, management scope or calendar day's records.
  const unfiltered = !(
    normalizedSearch ||
    invoiceStatus ||
    invoiceCurrency ||
    invoiceLabel
  );
  const fullHistory = useInfiniteQuery({
    ...invoiceHistoryQuery(actor, effectiveAll, today, {}),
    enabled: (query) =>
      mayRead &&
      !focused &&
      (unfiltered ||
        (query.state.data?.pages.length === 1 &&
          query.state.data.pages[0].next_cursor === null)),
  });
  const completePages =
    mayRead && !focused && fullHistory.isSuccess
      ? fullHistory.data.pages
      : undefined;
  const localOverview = useMemo(
    () => (completePages ? completeInvoiceOverview(completePages) : null),
    [completePages],
  );
  const [delayedSearch, setDelayedSearch] = useState(normalizedSearch);
  useEffect(() => {
    if (localOverview) return;
    const timeout = window.setTimeout(
      () => setDelayedSearch(normalizedSearch),
      250,
    );
    return () => window.clearTimeout(timeout);
  }, [normalizedSearch, localOverview]);
  const needle =
    localOverview || !normalizedSearch ? normalizedSearch : delayedSearch;
  const filters = {
    search: needle,
    status: invoiceStatus,
    currency: invoiceCurrency,
    label: invoiceLabel,
  };
  const remoteFilter = !unfiltered && !localOverview;
  const filteredHistory = useInfiniteQuery({
    ...invoiceHistoryQuery(actor, effectiveAll, today, filters),
    enabled: mayRead && !focused && remoteFilter && normalizedSearch === needle,
    placeholderData: (previous, query) =>
      query?.queryKey[1] === actor &&
      query.queryKey[3] === effectiveAll &&
      query.queryKey[4] === today
        ? previous
        : undefined,
  });
  const history = remoteFilter ? filteredHistory : fullHistory;
  // A denied history refresh must not trigger an alternate full-scope
  // payment read or redisplay totals retained in the query cache.
  const historyFailure = readFailure(history.error)?.key;
  const historyDenied =
    historyFailure === "readForbidden" || historyFailure === "readSession";
  const serverOverview = useQuery({
    ...invoiceOverviewQuery(actor, effectiveAll),
    enabled:
      mayRead &&
      !focused &&
      !localOverview &&
      !historyDenied &&
      (remoteFilter || fullHistory.isError || !!completePages),
  });
  const overview = historyDenied
    ? {
        data: undefined,
        isSuccess: false,
        isError: false,
        refetch: history.refetch,
      }
    : localOverview
      ? {
          data: localOverview,
          isSuccess: true,
          isError: false,
          refetch: fullHistory.refetch,
        }
      : serverOverview;
  const retryNext = canRetryNextPage(history);
  const historyFailed = history.isError && !retryNext;
  const waitingForSearch =
    normalizedSearch !== needle ||
    history.isPending ||
    history.isPlaceholderData;
  const invoicePages = historyFailed ? undefined : history.data?.pages;
  const matchedInvoices = useMemo(() => {
    const rows = mergeCursorItems(invoicePages);
    if (!localOverview || unfiltered) return rows;
    return filterInvoices(rows, {
      search: normalizedSearch,
      status: invoiceStatus,
      currency: invoiceCurrency,
      label: invoiceLabel,
    });
  }, [
    invoicePages,
    localOverview,
    unfiltered,
    normalizedSearch,
    invoiceStatus,
    invoiceCurrency,
    invoiceLabel,
  ]);
  // Only render one batch initially, even when the entire local result is
  // available for search, labels and totals. No cached data crosses scopes.
  const windowKey = JSON.stringify([
    actor,
    boundary,
    effectiveAll,
    today,
    normalizedSearch,
    invoiceStatus,
    invoiceCurrency,
    invoiceLabel,
  ]);
  const [expanded, setExpanded] = useState<{ key: string; limit: number }>();
  const limit = expanded?.key === windowKey ? expanded.limit : invoicePageSize;
  const moreLocal =
    invoicePages?.length === 1 &&
    !history.hasNextPage &&
    matchedInvoices.length > limit;
  const visibleInvoices = moreLocal
    ? matchedInvoices.slice(0, limit)
    : matchedInvoices;
  const loadNextInvoices = () => {
    if (moreLocal)
      setExpanded({ key: windowKey, limit: limit + invoicePageSize });
    else void history.fetchNextPage({ cancelRefetch: false });
  };
  const invoiceLabels = useMemo(
    () =>
      [...(overview.data?.labels ?? [])].sort((a, b) =>
        a.localeCompare(b, language),
      ),
    [overview.data?.labels, language],
  );
  const invoiceMonths = useMemo(
    () =>
      (overview.data?.months ?? []).map((month) => ({
        currency: month.currency,
        month: month.month,
        invoiced: Number(month.invoiced),
        paid: Number(month.paid),
        outstanding: Number(month.outstanding),
      })),
    [overview.data?.months],
  );
  const summaries = useMemo(() => {
    const earningGroups = personal ? [] : groupedEarnings(earnings.data ?? []);
    return currencyCodes.flatMap((currency) => {
      const fees = earningGroups.find((group) => group.currency === currency);
      const totals = overview.data?.totals.find(
        (group) => group.currency === currency,
      );
      if (!fees && !totals) return [];
      // Fees and invoices have separate sources. A single invoice can cover
      // several assignments, and partially paid invoices contribute cash.
      return [
        {
          currency,
          agreed: fees
            ? fees.expected +
              fees.review +
              fees.completed +
              fees.invoiced +
              fees.paid
            : null,
          invoiced: Number(totals?.invoiced ?? 0),
          outstanding: Number(totals?.outstanding ?? 0),
          paid: Number(totals?.paid ?? 0),
        },
      ];
    });
  }, [earnings.data, overview.data?.totals, personal]);
  const trendSource = manager || canSubmit ? "earnings" : "invoices";
  const trendQuery = trendSource === "earnings" ? earnings : overview;

  const exportController = useRef<AbortController | null>(null);
  useEffect(() => () => exportController.current?.abort(), []);
  const invoiceExport = useMutation({
    networkMode: "always",
    gcTime: 0,
    mutationFn: async ({ signal }: AbortController) => {
      await requireExportSession(actor, boundary);
      const rows = await collectInvoiceHistory(
        actor,
        effectiveAll,
        filters,
        signal,
      );
      await requireExportSession(actor, boundary);
      signal.throwIfAborted();
      if (!rows.length) throw new Error("invoice_history_empty");
      return invoicesDueFirst(rows, today);
    },
  });
  /** Deliver only the complete filtered result to the session that requested it. */
  function exportInvoices() {
    const controller = new AbortController();
    exportController.current = controller;
    invoiceExport.mutate(controller, {
      onSuccess(rows) {
        downloadCsv("luminovia-invoices.csv", [
          [
            t("invoiceNumber"),
            t("lecturer"),
            t("issued"),
            t("due"),
            t("total"),
            t("received"),
            "ISO 4217",
            t("status"),
            platformText("invoiceLabels"),
          ],
          ...rows.map((row) => [
            row.number,
            row.user_name,
            row.issued_on,
            row.due_on,
            row.total_amount,
            row.paid_amount,
            row.currency,
            t(
              seriesByInvoice.has(row.id) &&
                row.status === "paid" &&
                Number(row.total_amount) === 0
                ? "invoiceSeriesFullyCredited"
                : row.status,
            ),
            (row.labels ?? []).join(" | "),
          ]),
        ]);
        invoiceExport.reset();
      },
    });
  }
  const invoiceFilterCount = [
    invoiceStatus,
    invoiceLabel,
    invoiceCurrency,
  ].filter(Boolean).length;
  const hasInvoiceFilters = Boolean(normalizedSearch || invoiceFilterCount);

  /** Return keyboard focus to the search when the now-redundant reset action disappears. */
  function resetInvoiceFilters() {
    setInvoiceSearch("");
    setDelayedSearch("");
    setInvoiceStatus("");
    setInvoiceLabel("");
    setInvoiceCurrency("");
    invoiceSearchField.current?.focus();
  }
  const invoiceFilters = (
    <>
      <div className="result-tools finance-invoice-tools">
        <Field id="invoice-search" label={platformText("invoiceSearch")}>
          <input
            ref={invoiceSearchField}
            id="invoice-search"
            type="search"
            maxLength={160}
            value={invoiceSearch}
            onChange={(event) => setInvoiceSearch(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter") setDelayedSearch(normalizedSearch);
            }}
          />
        </Field>
        <ResultFilter
          label={t("invoiceFilters")}
          activeCount={invoiceFilterCount}
        >
          <div className="platform-filters">
            <Field
              id="invoice-status-filter"
              label={platformText("invoiceStatus")}
            >
              <select
                id="invoice-status-filter"
                value={invoiceStatus}
                onChange={(event) =>
                  setInvoiceStatus(
                    event.target.value as InvoiceRecord["status"] | "",
                  )
                }
              >
                <option value="">{platformText("allStatuses")}</option>
                {["submitted", "approved", "paid", "rejected", "cancelled"].map(
                  (status) => (
                    <option key={status} value={status}>
                      {t(status)}
                    </option>
                  ),
                )}
              </select>
            </Field>
            <Field
              id="invoice-label-filter"
              label={platformText("invoiceLabels")}
            >
              <select
                id="invoice-label-filter"
                value={invoiceLabel}
                onChange={(event) => setInvoiceLabel(event.target.value)}
              >
                <option value="">{platformText("allLabels")}</option>
                {invoiceLabels.map((label) => (
                  <option key={label} value={label}>
                    {label}
                  </option>
                ))}
              </select>
            </Field>
            <Field
              id="invoice-currency-filter"
              label={i18n.getFixedT(i18n.language)("currency")}
            >
              <select
                id="invoice-currency-filter"
                value={invoiceCurrency}
                onChange={(event) =>
                  setInvoiceCurrency(event.target.value as CurrencyCode | "")
                }
              >
                <option value="">{platformText("allCurrencies")}</option>
                {currencyCodes.map((code) => (
                  <option key={code} value={code}>
                    {code}
                  </option>
                ))}
              </select>
            </Field>
          </div>
        </ResultFilter>
      </div>
      <div className="finance-invoice-list-meta">
        {!waitingForSearch && !historyFailed && (
          <p role="status" className="result-filter-context">
            {t(
              history.hasNextPage ? "invoiceMatchesLoaded" : "invoiceMatches",
              {
                count: matchedInvoices.length,
              },
            )}
          </p>
        )}
        {hasInvoiceFilters && (
          <Button type="button" variant="ghost" onClick={resetInvoiceFilters}>
            {t("resetInvoiceFilters")}
          </Button>
        )}
      </div>
    </>
  );
  if (exportsOnly) {
    if (access.isPending || (personal && roles.isPending)) return <Loading />;
    if (access.isError || (personal && roles.isError))
      return (
        <ErrorState
          retry={() => {
            if (access.isError) void access.refetch();
            if (personal && roles.isError) void roles.refetch();
          }}
        />
      );
    if (!mayRead) return null;
    return (
      <section
        id="finance-lists"
        className="panel section-stack accounting-export-section"
      >
        <h2>{t("financeReportExports")}</h2>
        {manager && (
          <Suspense fallback={<Loading />}>
            <AssignmentFinanceExport
              key={`${actor}:${boundary}`}
              actor={actor}
              boundary={boundary}
              zone={zone}
            />
          </Suspense>
        )}
        <FinanceEarningsExport
          key={`${actor}:${boundary}:${effectiveAll}`}
          actor={actor}
          boundary={boundary}
          all={effectiveAll}
        />
        <div className="section-stack">
          <h3>{t("invoiceListExportTitle")}</h3>
          {invoiceFilters}
          {historyFailed && <ErrorState retry={() => void history.refetch()} />}
          {overview.isError && (
            <ErrorState retry={() => void overview.refetch()} />
          )}
          {waitingForSearch && <Loading />}
          {(effectiveAll || canSubmit) && seriesRecords.isError && (
            <ErrorState retry={() => void seriesRecords.refetch()} />
          )}
          {invoiceExport.isError && (
            <Notice kind="error">{t("invoiceExportFailed")}</Notice>
          )}
          <div>
            <Button
              variant="secondary"
              disabled={
                !online ||
                waitingForSearch ||
                !visibleInvoices.length ||
                ((effectiveAll || canSubmit) && !seriesRecords.isSuccess) ||
                invoiceExport.isPending
              }
              onClick={exportInvoices}
            >
              <Download size={16} />
              {t(
                invoiceExport.isPending
                  ? "invoiceExportLoading"
                  : "exportInvoices",
              )}
            </Button>
          </div>
        </div>
      </section>
    );
  }
  function closeInvoiceForm() {
    setSubmitting(false);
    setSelectedException(null);
    setInvoiceCorrection(null);
    clearInvoiceLink();
  }
  const invoiceDialog = (
    <Dialog
      open={submitting}
      closeDisabled={invoiceBusy}
      onOpenChange={(open) => {
        if (!open) closeInvoiceForm();
      }}
      title={t(
        selectedSeries
          ? selectedSeries.kind === "interim"
            ? "invoiceSeriesSubmitInterim"
            : "invoiceSeriesSubmitFinal"
          : selectedException
            ? "submitInvoiceException"
            : invoiceCorrection
              ? "resubmitInvoice"
              : "createInvoice",
      )}
      description={
        invoiceCorrection
          ? t("resubmitInvoiceHint", { number: invoiceCorrection.number })
          : t(
              selectedSeries
                ? "invoiceSeriesPdfHelp"
                : selectedException
                  ? "invoiceExceptionPdfHelp"
                  : "invoiceHint",
            )
      }
    >
      {submitting && (
        <SubmitInvoice
          key={
            selectedException?.id ??
            invoiceCorrection?.id ??
            requestedClaimId ??
            "manual"
          }
          actor={actor}
          zone={zone}
          initialClaimId={requestedClaimId}
          correction={invoiceCorrection ?? undefined}
          exception={selectedException ?? undefined}
          seriesClaims={seriesClaims}
          invoiceNow={invoiceNow}
          seriesStatus={seriesRecords.status}
          retrySeries={() => void seriesRecords.refetch()}
          onPending={setInvoiceBusy}
          onDone={(receipt) => {
            setInvoiceReceipt(receipt);
            closeInvoiceForm();
          }}
        />
      )}
    </Dialog>
  );
  const invoiceConfirmation = invoiceReceipt && (
    <Notice kind="success">
      {t("invoiceSubmittedReceipt", { number: invoiceReceipt.number })}{" "}
      {z.uuid().safeParse(invoiceReceipt.id).success && (
        <Button asChild size="sm" variant="secondary">
          <Link
            to={`/finance?invoice=${encodeURIComponent(invoiceReceipt.id)}`}
          >
            {t("viewSubmittedInvoice")}
          </Link>
        </Button>
      )}
    </Notice>
  );
  if (linkedSeriesId) {
    const series = exactSeries.isSuccess
      ? exactSeries.data.find((row) => row.claim_id === linkedSeriesId)
      : undefined;
    return (
      <>
        <PageHeading
          title={t("platformFinance", { ns: "translation" })}
          action={
            <Button type="button" variant="secondary" onClick={closeSeries}>
              {t("financeOverview", { ns: "translation" })}
            </Button>
          }
        />
        {!online ? (
          <Notice>{t("offline", { ns: "translation" })}</Notice>
        ) : exactSeries.isPending ? (
          <Loading />
        ) : exactSeries.isError ? (
          <ErrorState retry={() => void exactSeries.refetch()} />
        ) : series ? (
          <ManageInvoiceSeries
            key={series.claim_id}
            actor={actor}
            claimId={series.claim_id}
            title={series.title}
            canManageCorrections={series.lecturer_id !== actor}
            close={closeSeries}
          />
        ) : (
          <Notice>{t("linkedSeriesUnavailable")}</Notice>
        )}
      </>
    );
  }
  if (linkedRecord) {
    const invoice = exactInvoice.isSuccess
      ? exactInvoice.data.find(
          ({ id, user_id }) =>
            id === linkedInvoice &&
            (scope === "staff" ? user_id !== actor : user_id === actor),
        )
      : undefined;
    return (
      <>
        <PageHeading
          title={t(scope === "staff" ? "platformFinance" : "myFinance", {
            ns: "translation",
          })}
          action={
            <Button asChild variant="secondary">
              <Link to={scope === "staff" ? "/admin/finance" : "/finance"}>
                {t("financeOverview", { ns: "translation" })}
              </Link>
            </Button>
          }
        />
        {invoiceConfirmation}
        {!online ? (
          <Notice>{t("offline", { ns: "translation" })}</Notice>
        ) : linkedReviewRequest ? (
          <InvoiceReviewQueue
            key={linkedReviewRequest}
            actor={actor}
            request={linkedReviewRequest}
          />
        ) : exactInvoice.isPending ? (
          <Loading />
        ) : exactInvoice.isError ? (
          <ErrorState retry={() => void exactInvoice.refetch()} />
        ) : invoice ? (
          <InvoiceCard
            key={invoice.id}
            actor={actor}
            invoice={invoice}
            manager={manager}
            zone={zone}
            today={today}
            series={seriesByInvoice.get(invoice.id)}
            onResubmit={
              canSubmit && seriesRecords.isSuccess
                ? prepareCorrection
                : undefined
            }
          />
        ) : (
          <Notice>
            {t(
              scope === "staff"
                ? "linkedInvoiceUnavailable"
                : "linkedOwnInvoiceUnavailable",
            )}
          </Notice>
        )}
        {invoiceDialog}
      </>
    );
  }
  return (
    <>
      <header className="finance-overview-header">
        <PageHeading
          title={
            scope === "staff"
              ? t("platformFinance", { ns: "translation" })
              : t("myFinance", { ns: "translation" })
          }
          action={
            canSubmit && (
              <Button
                disabled={!online}
                onClick={() => {
                  setSelectedException(null);
                  setSubmitting(true);
                }}
              >
                <Plus size={17} />
                {t("createInvoice")}
              </Button>
            )
          }
        />
      </header>
      {invoiceConfirmation}
      {requestedClaim && requestedClaimBlocked && (
        <Notice>
          {requestedClaimBlocked === "invoiced"
            ? t("requestedClaimInvoiced", { title: requestedClaim.title })
            : requestedClaimBlocked === "series"
              ? t("requestedClaimSeries", { title: requestedClaim.title })
              : requestedClaimBlocked === "zero"
                ? t("requestedClaimZeroAmount", { title: requestedClaim.title })
                : requestedClaimBlocked === "review"
                  ? t("requestedClaimReview", { title: requestedClaim.title })
                  : requestedClaim.invoice_eligible_at
                    ? t("requestedClaimUpcomingAt", {
                        title: requestedClaim.title,
                        date: dateTime(
                          requestedClaim.invoice_eligible_at,
                          i18n.language,
                          zone,
                        ),
                      })
                    : t("requestedClaimUpcoming", {
                        title: requestedClaim.title,
                      })}{" "}
          {requestedClaimBlocked === "invoiced" &&
            requestedClaim.invoice_id && (
              <Button asChild size="sm" variant="secondary">
                <Link
                  to={`/finance?invoice=${encodeURIComponent(requestedClaim.invoice_id)}`}
                >
                  {t("requestedClaimViewInvoice")}
                </Link>
              </Button>
            )}{" "}
          <Button
            type="button"
            size="sm"
            variant="ghost"
            onClick={clearInvoiceLink}
          >
            {t("requestedClaimDismiss")}
          </Button>
        </Notice>
      )}
      <div className="section-stack finance-overview">
        {manager && (
          <Suspense fallback={<Loading />}>
            <RevenueForecast actor={actor} zone={zone} compact />
          </Suspense>
        )}
        {mayRead && teaching && (
          <PersonalConfirmedWork
            actor={actor}
            zone={zone}
            earnings={earnings}
          />
        )}
        {mayRead &&
          (personal || earnings.isSuccess) &&
          overview.isSuccess &&
          summaries.length > 0 && (
            <section
              aria-label={t(
                personal ? "personalInvoiceSummary" : "financeSummary",
              )}
            >
              <h2>
                {t(personal ? "personalInvoiceSummary" : "financeSummary")}
              </h2>
              <p className="muted commercial-small">
                {t(
                  personal
                    ? "personalInvoiceSummaryBasis"
                    : "financeSummaryBasis",
                )}
              </p>
              <div className="commercial-currency-grid">
                {summaries.map((group) => (
                  <section
                    className="panel commercial-currency"
                    key={group.currency}
                  >
                    <div className="commercial-section-heading">
                      <h3>{group.currency}</h3>
                      <Wallet size={21} aria-hidden="true" />
                    </div>
                    <dl>
                      {(
                        [
                          ["agreed", "earnings"],
                          ["invoiced", "invoiced"],
                          ["outstanding", "invoiceOutstanding"],
                          ["paid", "paid"],
                        ] as const
                      )
                        .filter(([field]) => !personal || field !== "agreed")
                        .map(([field, label]) => (
                          <div key={field}>
                            <dt>{t(label)}</dt>
                            <dd>
                              {group[field] === null
                                ? "—"
                                : money(
                                    group[field],
                                    group.currency,
                                    i18n.language,
                                  )}
                            </dd>
                          </div>
                        ))}
                    </dl>
                  </section>
                ))}
              </div>
            </section>
          )}
        {mayRead && overview.isError && (
          <ErrorState retry={() => void overview.refetch()} />
        )}
        {online && (manager || canSubmit) && (
          <Suspense fallback={<Loading />}>
            <ExpensesPanel
              actor={actor}
              boundary={boundary}
              zone={zone}
              manager={manager}
            />
          </Suspense>
        )}
        {scope === "staff" && <RevenuePanel />}
        {mayRead && trendQuery.isSuccess && (
          <FinanceTrendChart
            earnings={earnings.data}
            invoiceMonths={invoiceMonths}
            source={trendSource}
            zone={zone}
          />
        )}
        {canSubmit && <MyInvoiceReviewRequests actor={actor} zone={zone} />}
        {canSubmit && <MyInvoiceSeriesCorrections actor={actor} />}
        {canSubmit && (
          <MyInvoiceExceptions
            actor={actor}
            onSubmit={(approval) => {
              setSelectedException(approval);
              setSubmitting(true);
            }}
          />
        )}
        {canSubmit && (
          <MyInvoiceSeries
            entries={seriesEntries}
            onSubmit={(entry) => {
              setSelectedException(entry);
              setSubmitting(true);
            }}
          />
        )}
        {(effectiveAll || canSubmit) && seriesRecords.isError && (
          <Notice>
            {t("invoiceSeriesWarning")}{" "}
            <Button
              type="button"
              size="sm"
              variant="secondary"
              disabled={!online}
              onClick={() => void seriesRecords.refetch()}
            >
              {t("invoiceSeriesRetry")}
            </Button>
          </Notice>
        )}
        {manager && (
          <>
            <InvoiceReviewQueue actor={actor} />
            <FinancePendingInvoiceExceptions actor={actor} />
          </>
        )}
        {manager && <CompanyFinanceReviews actor={actor} zone={zone} />}
        <p className="muted commercial-small">
          {t("originalCurrency")} {t("invoiceBasis")}
        </p>
      </div>
      {access.isPending || (personal && roles.isPending) ? (
        <Loading />
      ) : access.isError || (personal && roles.isError) ? (
        <ErrorState
          retry={() => {
            if (access.isError) void access.refetch();
            if (personal && roles.isError) void roles.refetch();
          }}
        />
      ) : mayRead ? (
        <>
          <section className="panel commercial-section">
            <div className="commercial-section-heading">
              <h2>{t("earnings")}</h2>
            </div>
            {earnings.isPending ? (
              <Loading />
            ) : earnings.isError ? (
              <ErrorState retry={() => void earnings.refetch()} />
            ) : earnings.data.length ? (
              <EarningsTable
                actor={actor}
                rows={earnings.data}
                manager={effectiveAll}
                zone={zone}
                manageSeries={manager ? setManageSeries : undefined}
                invoiceAction={
                  canSubmit &&
                  (seriesRecords.isSuccess || seriesRecords.isError)
                    ? (row) =>
                        row.lecturer_id === actor &&
                        !row.invoice_id &&
                        !seriesClaims.has(row.claim_id) &&
                        invoiceReady(row, invoiceNow) ? (
                          <Button
                            size="sm"
                            variant="secondary"
                            disabled={!online}
                            onClick={() => {
                              setSelectedException(null);
                              const next = new URLSearchParams(searchParams);
                              next.set("claim", row.claim_id);
                              setSearchParams(next);
                            }}
                          >
                            {t("submitCourseInvoice")}
                          </Button>
                        ) : null
                    : undefined
                }
              />
            ) : (
              <p className="muted">{t("noEarnings")}</p>
            )}
          </section>
          <section
            className="commercial-section"
            aria-labelledby="finance-invoice-list-title"
            aria-busy={waitingForSearch}
          >
            <div className="commercial-section-heading">
              <h2 id="finance-invoice-list-title">
                <FileText size={22} />
                {t("invoices")}
              </h2>
              <Button asChild variant="secondary">
                <Link
                  to={{
                    pathname: financeRoots[scope] + "/exports",
                    hash: "#finance-lists",
                  }}
                  state={{
                    actor,
                    scope,
                    search: invoiceSearch,
                    status: invoiceStatus,
                    currency: invoiceCurrency,
                    label: invoiceLabel,
                  }}
                >
                  {t("financeExports", { ns: "translation" })}
                </Link>
              </Button>
            </div>
            {invoiceFilters}
            {waitingForSearch && <Loading />}
            {historyFailed ? (
              <ErrorState retry={() => void history.refetch()} />
            ) : visibleInvoices.length ? (
              <div className="commercial-contract-grid">
                {visibleInvoices.map((invoice) => (
                  <InvoiceCard
                    key={invoice.id}
                    actor={actor}
                    invoice={invoice}
                    manager={manager}
                    zone={zone}
                    today={today}
                    series={seriesByInvoice.get(invoice.id)}
                    onResubmit={
                      canSubmit && seriesRecords.isSuccess
                        ? prepareCorrection
                        : undefined
                    }
                  />
                ))}
              </div>
            ) : !waitingForSearch ? (
              <div className="panel commercial-empty">
                <Receipt size={34} aria-hidden="true" />
                <p>
                  {t(hasInvoiceFilters ? "noMatchingInvoices" : "noInvoices")}
                </p>
              </div>
            ) : null}
            {!waitingForSearch &&
              (retryNext ? (
                <NextPageError
                  retry={loadNextInvoices}
                  disabled={!online || history.isFetching}
                />
              ) : !historyFailed && (moreLocal || history.hasNextPage) ? (
                <div className="form-actions">
                  <Button
                    type="button"
                    variant="secondary"
                    disabled={!online || history.isFetching}
                    onClick={loadNextInvoices}
                  >
                    {t("loadMoreInvoices")}
                  </Button>
                </div>
              ) : null)}
          </section>
        </>
      ) : null}
      {seriesDialog && (
        <ManageInvoiceSeries
          key={seriesDialog.claim_id}
          actor={actor}
          claimId={seriesDialog.claim_id}
          title={seriesDialog.title}
          canManageCorrections={seriesDialog.lecturer_id !== actor}
          close={closeSeries}
        />
      )}
      {invoiceDialog}
    </>
  );
}
