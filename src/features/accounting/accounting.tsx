import { financeRoots, type FinanceScope } from "../../app/finance-access";
import { Link, useSearchParams } from "react-router-dom";
import { commercialAccessQuery } from "../commercial/api";
/** Accounting UI: scoped invoice selection, format-validated external evidence and
 * server-confirmed exports; business mutations require an online response. */
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { mergeCursorItems } from "../../lib/cursor-rows";
import { canRetryNextPage } from "../../lib/paged-read";
import { useRequestKey } from "../../lib/request-key";
import {
  installationBrand,
  portalInternalEdition,
} from "../../lib/installation-brand";
import { lazy, Suspense, useMemo, useState } from "react";
import { z } from "zod";
import {
  useInfiniteQuery,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { DateTime } from "luxon";
import { Download, FileCheck2, Plus } from "lucide-react";
import { useAuth } from "../auth/auth-context";
import { requireExportSession } from "../auth/export-session";
import { sessionCacheBoundary } from "../auth/session-cache-boundary";
import {
  uploadDocument,
  saveDownload,
  type PortalDocument,
} from "../files/api";
import { requireOnline, useOnline } from "../../lib/online";
import { zonedInstant } from "../../lib/dates";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import {
  ErrorState,
  Field,
  Loading,
  NextPageError,
  Notice,
  PageHeading,
} from "../../components/common";
import {
  accountingAccessQuery,
  accountingAmount,
  accountingCents,
  accountingInvoicesQuery,
  accountingKeys,
  accountingWrite,
  createAccountingExport,
  customerClaimsQuery,
  customerSettlementQuery,
  downloadAccounting,
  type AccountingInvoice,
  type AccountingSource,
} from "./api";
import { CustomerCreditNotes } from "./credit-notes";
import { CustomerInvoiceMetadata } from "./customer-invoice-metadata";
import { CustomerSettlementPanel } from "./customer-settlement";
import { SettlementJournalButton } from "./settlement-journal";
import { CompanySpendingExports } from "../commercial/company-spending-chart";
import "./i18n";
import "./accounting.css";

const FinanceExportReports = lazy(() =>
  import("../commercial/finance").then(({ FinancePage }) => ({
    default: FinancePage,
  })),
);

const FinanceAnalyticsExports = lazy(() =>
  import("../analytics/analytics").then(({ FinanceAnalyticsExports }) => ({
    default: FinanceAnalyticsExports,
  })),
);

const CompanyInvoiceIntake = lazy(() =>
  import("./company-invoice-intake").then(({ CompanyInvoiceIntake }) => ({
    default: CompanyInvoiceIntake,
  })),
);

/** Record an issued PDF and its supplied values without repricing agreements. */
function CustomerInvoiceForm({
  actor,
  onDone,
  onDenied,
}: {
  actor: string;
  onDone: () => void;
  onDenied: () => void;
}) {
  const { t } = useTranslation("accounting");
  const online = useOnline();
  const client = useQueryClient();
  const claims = useQuery(customerClaimsQuery(actor, true));
  const [selected, setSelected] = useState<string[]>([]);
  const [document, setDocument] = useState<PortalDocument | null>(null);
  const [form, setForm] = useState({
    number: "",
    issued: "",
    due: "",
    total: "",
    difference: "",
  });
  const [reviewed, setReviewed] = useState<string | null>(null);
  const [importingMetadata, setImportingMetadata] = useState(false);
  const key = useRequestKey(),
    uploadKey = useRequestKey();
  const chosen =
    claims.data?.filter((c) => selected.includes(c.claim_id)) ?? [];
  const first = chosen[0];
  const accepted = chosen.reduce(
    (sum, c) => sum + accountingCents(c.accepted_charge),
    0n,
  );
  // The declaration applies only to these displayed invoice values, selected
  // immutable charge references and this exact clean PDF version. It excludes
  // locale/session tokens, preserving unchanged drafts through their refresh.
  const review =
    document?.status === "clean" &&
    selected.length > 0 &&
    chosen.length === selected.length
      ? JSON.stringify({
          number: form.number.trim(),
          issued_on: form.issued,
          due_on: form.due,
          total_amount: form.total,
          difference_reason: form.difference.trim(),
          document_id: document.id,
          document_version_id: document.current_version_id,
          claims: chosen
            .map((c) => ({
              claim_id: c.claim_id,
              job_id: c.job_id,
              organisation_id: c.organisation_id,
              currency: c.currency,
              accepted_charge: c.accepted_charge,
            }))
            .sort((a, b) => a.claim_id.localeCompare(b.claim_id)),
        })
      : null;
  const checked = review !== null && reviewed === review;
  const upload = useMutation({
    mutationFn: async (file: File) => {
      requireOnline();
      setReviewed(null);
      setDocument(null);
      if (
        file.type !== "application/pdf" &&
        !file.name.toLowerCase().endsWith(".pdf")
      )
        throw new Error("invalid_pdf");
      const signature = JSON.stringify([
        file.name,
        file.size,
        file.lastModified,
      ]);
      const uploadKeyId = uploadKey.forInput(signature);
      return uploadDocument(file, {
        scope: "personal",
        kind: "material",
        ownerId: actor,
        clientId: uploadKeyId,
      });
    },
    onSuccess: setDocument,
  });
  const save = useMutation({
    mutationFn: async () => {
      if (
        !document ||
        !checked ||
        !chosen.length ||
        chosen.length !== selected.length ||
        selected.length > 50 ||
        !first ||
        document.status !== "clean" ||
        !DateTime.fromISO(form.issued).isValid ||
        !DateTime.fromISO(form.due).isValid ||
        form.due < form.issued ||
        accountingCents(form.total) <= 0n ||
        (accountingCents(form.total) !== accepted &&
          form.difference.trim().length < 5)
      )
        throw new Error("accounting_invalid");
      const payload = {
        claim_ids: selected,
        number: form.number.trim(),
        issued_on: form.issued,
        due_on: form.due,
        currency: first.currency,
        total_amount: form.total,
        document_version_id: document.current_version_id,
        difference_reason: form.difference.trim(),
      };
      const signature = JSON.stringify(payload);
      const keyId = key.forInput(signature);
      return accountingWrite("register_customer_invoice", {
        p_payload: payload,
        p_request_id: keyId,
      });
    },
    onSuccess: async () => {
      await client.invalidateQueries({ queryKey: accountingKeys.all(actor) });
      onDone();
    },
    onError: (error) => {
      if (isDatabasePermissionDenied(error)) onDenied();
    },
  });
  const busy =
    save.isPending || upload.isPending || importingMetadata || !online;
  // Reverting an edit still needs a fresh explicit review. The request-key
  // ledger remains untouched so identical response-loss retries stay stable.
  const set = (name: string, value: string) => {
    setReviewed(null);
    setForm((current) => ({ ...current, [name]: value }));
  };
  if (claims.isPending) return <Loading />;
  if (claims.isError) return <ErrorState retry={() => void claims.refetch()} />;
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        save.mutate();
      }}
    >
      <p>{t("registerHint")}</p>
      <p className="accounting-hint">{t("noTaxClaim")}</p>
      <CustomerInvoiceMetadata
        disabled={busy}
        onLoading={(active) => {
          setImportingMetadata(active);
          if (active) setReviewed(null);
        }}
        onLoad={(metadata) => {
          setReviewed(null);
          setForm({
            number: metadata.number,
            issued: metadata.issued_on,
            due: metadata.due_on,
            total: metadata.total_amount,
            difference: metadata.difference_reason ?? "",
          });
        }}
      />
      <fieldset className="accounting-claims">
        <legend>{t("claims")}</legend>
        {!claims.data.length ? (
          <p>{t("noClaims")}</p>
        ) : (
          claims.data.map((c) => (
            <label className="accounting-pick" key={c.claim_id}>
              <input
                type="checkbox"
                checked={selected.includes(c.claim_id)}
                disabled={
                  busy ||
                  (!selected.includes(c.claim_id) &&
                    Boolean(first) &&
                    (c.currency !== first.currency ||
                      c.organisation_id !== first.organisation_id ||
                      selected.length >= 50))
                }
                onChange={(event) => {
                  setReviewed(null);
                  setSelected((ids) =>
                    event.target.checked
                      ? [...ids, c.claim_id]
                      : ids.filter((id) => id !== c.claim_id),
                  );
                }}
              />
              <span>
                {c.title}
                <small>
                  {c.organisation_name} · {c.accepted_charge} {c.currency}
                </small>
              </span>
            </label>
          ))
        )}
      </fieldset>
      {first && (
        <p>
          {t("accepted")}:{" "}
          <strong>
            {accountingAmount(accepted)} {first.currency}
          </strong>
        </p>
      )}
      <Field id="customer-invoice-number" label={t("number")}>
        <input
          id="customer-invoice-number"
          value={form.number}
          maxLength={80}
          required
          disabled={busy}
          onChange={(e) => set("number", e.target.value)}
        />
      </Field>
      <div className="form-row">
        <Field id="customer-invoice-issued" label={t("issued")}>
          <input
            id="customer-invoice-issued"
            type="date"
            value={form.issued}
            required
            disabled={busy}
            onChange={(e) => set("issued", e.target.value)}
          />
        </Field>
        <Field id="customer-invoice-due" label={t("due")}>
          <input
            id="customer-invoice-due"
            type="date"
            value={form.due}
            required
            disabled={busy}
            onChange={(e) => set("due", e.target.value)}
          />
        </Field>
      </div>
      <Field id="customer-invoice-total" label={t("total")} hint={t("amount")}>
        <input
          id="customer-invoice-total"
          inputMode="decimal"
          pattern="(0|[1-9][0-9]{0,9})\.[0-9]{2}"
          value={form.total}
          required
          disabled={busy}
          onChange={(e) => set("total", e.target.value)}
        />
      </Field>
      <Field
        id="customer-invoice-difference"
        label={t("difference")}
        hint={t("differenceHint")}
      >
        <textarea
          id="customer-invoice-difference"
          value={form.difference}
          maxLength={1000}
          disabled={busy}
          onChange={(e) => set("difference", e.target.value)}
        />
      </Field>
      <Field id="customer-invoice-pdf" label={t("pdf")}>
        <input
          id="customer-invoice-pdf"
          type="file"
          accept="application/pdf,.pdf"
          disabled={busy}
          onChange={(e) => {
            const file = e.target.files?.[0];
            e.target.value = "";
            if (file) upload.mutate(file);
          }}
        />
      </Field>
      {upload.isPending && <Loading />}
      {document && (
        <p>
          <FileCheck2 size={18} aria-hidden="true" /> {document.original_name}
        </p>
      )}
      <label className="accounting-pick accounting-review">
        <input
          type="checkbox"
          checked={checked}
          disabled={busy || review === null}
          required
          onChange={(e) => setReviewed(e.target.checked ? review : null)}
        />
        <span>{t("confirmDocument")}</span>
      </label>
      {(upload.isError || save.isError) && (
        <Notice kind="error">
          {t(
            save.error?.message === "customer_staffing_already_billed"
              ? "staffingAlreadyBilled"
              : save.error?.message === "accounting_invalid"
                ? "invalid"
                : "error",
          )}
        </Notice>
      )}
      <Button type="submit" disabled={busy || !checked}>
        {t("saveInvoice")}
      </Button>
    </form>
  );
}

/** Record known payments or immutable reversals; the server locks the invoice
 * and rechecks its current outstanding balance before committing. */
function CustomerPaymentForm({
  invoice,
  actor,
  onDone,
  onDenied,
}: {
  invoice: AccountingInvoice;
  actor: string;
  onDone: () => void;
  onDenied: () => void;
}) {
  const { t } = useTranslation("accounting");
  const online = useOnline();
  const client = useQueryClient();
  const settlement = useQuery(customerSettlementQuery(actor, invoice.id));
  const settlementData = settlement.data;
  const remainingReceipt = settlementData
    ? accountingCents(settlementData.original_total) -
      accountingCents(settlementData.received_total)
    : 0n;
  const [amount, setAmount] = useState("");
  const [at, setAt] = useState("");
  const [reference, setReference] = useState("");
  const [reason, setReason] = useState("");
  const key = useRequestKey();
  const write = useMutation({
    mutationFn: async (paymentId: string | null) => {
      const payload: Record<string, unknown> = { p_invoice_id: invoice.id };
      const name = paymentId
        ? "reverse_customer_invoice_payment"
        : "record_customer_invoice_payment";
      if (paymentId) {
        if (reason.trim().length < 5) throw new Error("accounting_invalid");
        payload.p_payment_id = paymentId;
        payload.p_reason = reason;
      } else {
        const instant = zonedInstant(at, "UTC");
        if (
          !instant ||
          accountingCents(amount) <= 0n ||
          accountingCents(amount) > remainingReceipt ||
          !reference.trim()
        )
          throw new Error("accounting_invalid");
        payload.p_amount = amount;
        payload.p_paid_at = instant;
        payload.p_reference = reference;
      }
      const signature = JSON.stringify({ name, payload });
      const keyId = key.forInput(signature);
      return accountingWrite(name, {
        ...payload,
        p_request_id: keyId,
      });
    },
    onSuccess: async () => {
      await client.invalidateQueries({ queryKey: accountingKeys.all(actor) });
      onDone();
    },
    onError: (error) => {
      if (isDatabasePermissionDenied(error)) onDenied();
    },
  });
  const busy = write.isPending || !online;
  if (
    settlement.isPending ||
    (!settlement.isFetchedAfterMount && settlement.isFetching)
  )
    return <Loading />;
  if (settlement.isError || !settlementData?.can_manage)
    return <ErrorState retry={() => void settlement.refetch()} />;
  return (
    <div>
      <p>
        {invoice.number} ·{" "}
        {t("netDueAmount", {
          amount: settlementData.outstanding_total,
          currency: invoice.currency,
        })}
      </p>
      <p className="accounting-hint">
        {t("maximumActualReceipt", {
          amount: accountingAmount(remainingReceipt),
          currency: invoice.currency,
        })}
      </p>
      <p className="accounting-hint">{t("paymentHint")}</p>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          write.mutate(null);
        }}
      >
        <Field id="customer-payment-amount" label={t("amount")}>
          <input
            id="customer-payment-amount"
            value={amount}
            inputMode="decimal"
            pattern="(0|[1-9][0-9]{0,9})\.[0-9]{2}"
            required
            disabled={busy}
            onChange={(e) => setAmount(e.target.value)}
          />
        </Field>
        <Field id="customer-payment-at" label={t("paymentAt")}>
          <input
            id="customer-payment-at"
            type="datetime-local"
            value={at}
            required
            disabled={busy}
            onChange={(e) => setAt(e.target.value)}
          />
        </Field>
        <Field id="customer-payment-ref" label={t("reference")}>
          <input
            id="customer-payment-ref"
            value={reference}
            maxLength={200}
            required
            disabled={busy}
            onChange={(e) => setReference(e.target.value)}
          />
        </Field>
        <Button type="submit" disabled={busy || remainingReceipt <= 0n}>
          {t("savePayment")}
        </Button>
      </form>
      <h3>{t("paymentHistory")}</h3>
      <ol className="accounting-history">
        {invoice.payments.map((p) => (
          <li key={p.id}>
            {p.amount} {p.currency} · {p.reference}
            {p.reverses_id && <> · {t("reversed")}</>}
            {!p.reverses_id &&
              !invoice.payments.some((other) => other.reverses_id === p.id) && (
                <Button
                  variant="secondary"
                  disabled={busy || reason.trim().length < 5}
                  onClick={() => write.mutate(p.id)}
                >
                  {t("reverseButton")}
                </Button>
              )}
          </li>
        ))}
      </ol>
      <Field id="customer-payment-reason" label={t("reverseReason")}>
        <textarea
          id="customer-payment-reason"
          value={reason}
          maxLength={1000}
          disabled={busy}
          onChange={(e) => setReason(e.target.value)}
        />
      </Field>
      {write.isError && (
        <Notice kind="error">
          {t(
            write.error?.message === "payment_already_recorded"
              ? "duplicatePayment"
              : write.error?.message === "accounting_invalid"
                ? "invalid"
                : "error",
          )}
        </Notice>
      )}
    </div>
  );
}

/** Actor-bound accounting route. Capability changes suppress stale restricted
 * sources; every export and PDF still checks current database permission. */
export function AccountingPage({
  scope = "personal",
  exportsOnly = false,
}: { scope?: FinanceScope; exportsOnly?: boolean } = {}) {
  const { session } = useAuth();
  const actor = session!.user.id;
  const boundary = sessionCacheBoundary(session?.access_token);
  const { t } = useTranslation("accounting");
  const online = useOnline();
  const client = useQueryClient();
  const access = useQuery(accountingAccessQuery(actor));
  const submission = useQuery({
    ...commercialAccessQuery(actor),
    enabled: scope === "personal" && !exportsOnly,
  });
  const [selectedSource, setSource] = useState<AccountingSource>();
  const sources: AccountingSource[] = [];
  if (scope === "personal") sources.push("own");
  if (scope === "staff" && access.data?.can_export_all_lecturers)
    sources.push("lecturer_all");
  if (scope !== "personal" && access.data?.can_export_customer)
    sources.push("customer");
  const canManageCustomer =
    !exportsOnly &&
    scope === "staff" &&
    access.data?.can_manage_customer_invoices === true;
  const [params, setParams] = useSearchParams();
  const requestedInvoice = canManageCustomer
    ? z.uuid().safeParse(params.get("customerInvoice")).data
    : undefined;
  const source =
    scope === "personal"
      ? "own"
      : (selectedSource ??
        (requestedInvoice ? "customer" : (sources[0] ?? "customer")));
  // The company route uses membership and the customer projection even when
  // the same account has fetched platform finance data in another route.
  const requestSource = scope === "company" ? "company" : source;
  const [selected, setSelected] = useState<string[]>([]);
  const [register, setRegister] = useState(false);
  const [payment, setPayment] = useState<AccountingInvoice | null>(null);
  const [creditInvoice, setCreditInvoice] = useState<AccountingInvoice | null>(
    null,
  );
  const [settlementInvoice, setSettlementInvoice] =
    useState<AccountingInvoice | null>(null);
  const activeSettlement =
    settlementInvoice ??
    (requestedInvoice ? { id: requestedInvoice, number: "" } : null);
  const [saved, setSaved] = useState(false);
  const [snapshot, setSnapshot] = useState<{
    id: string;
    count: number;
    sha256: string;
  } | null>(null);
  const [downloadFailed, setDownloadFailed] = useState(false);
  const [denied, setDenied] = useState(false);
  const sourceAllowed = access.isSuccess && sources.includes(source);
  const invoices = useInfiniteQuery({
    ...accountingInvoicesQuery(actor, requestSource),
    enabled: sourceAllowed,
  });
  const retryNext = canRetryNextPage(invoices);
  const invoicesFailed = invoices.isError && !retryNext;
  const invoicesDenied = isDatabasePermissionDenied(invoices.error);
  if (invoicesDenied && !denied) setDenied(true);
  const pages =
    sourceAllowed && !invoicesFailed ? invoices.data?.pages : undefined;
  const rows = useMemo(() => mergeCursorItems(pages), [pages]);
  const loadNextPage = () =>
    void invoices.fetchNextPage({ cancelRefetch: false });
  const retry = useRequestKey();
  const exportRecords = useMutation({
    gcTime: 0,
    networkMode: "always",
    mutationFn: async () => {
      await requireExportSession(actor, boundary);
      const signature = JSON.stringify({ source: requestSource, selected });
      const retryId = retry.forInput(signature);
      const result = await createAccountingExport(
        requestSource,
        selected,
        retryId,
      );
      await requireExportSession(actor, boundary);
      return result;
    },
    onError: (error) => {
      if (isDatabasePermissionDenied(error)) setDenied(true);
    },
  });

  /** Only the mounted export action may deliver the server-confirmed snapshot. */
  function exportInvoices(format: "json" | "csv") {
    setDownloadFailed(false);
    exportRecords.mutate(undefined, {
      onSuccess(result) {
        try {
          if (!navigator.onLine) return;
          downloadAccounting(result, format);
          setSnapshot({
            id: result.id,
            count: result.invoices.length,
            sha256: result.sha256,
          });
          retry.clear();
        } catch {
          setDownloadFailed(true);
        } finally {
          // The receipt needs only the export metadata after download.
          exportRecords.reset();
        }
      },
    });
  }

  const complete = () => {
    setSaved(true);
    setRegister(false);
    setPayment(null);
  };
  const pdf = useMutation({
    mutationFn: (invoice: AccountingInvoice) => {
      requireOnline();
      return saveDownload(
        invoice.document_id,
        `${invoice.number}.pdf`,
        invoice.document_version_id,
      );
    },
    onError: (error) => {
      if (isDatabasePermissionDenied(error)) setDenied(true);
    },
  });
  if (access.isPending) return <Loading />;
  if (access.isError) return <ErrorState retry={() => void access.refetch()} />;
  if (denied || invoicesDenied)
    return (
      <ErrorState
        retry={() =>
          void (async () => {
            await access.refetch();
            await client.resetQueries({
              queryKey: [...accountingKeys.all(actor), "invoices"],
            });
            setSelected([]);
            setSnapshot(null);
            setRegister(false);
            setPayment(null);
            setCreditInvoice(null);
            setSettlementInvoice(null);
            setDenied(false);
          })()
        }
      />
    );
  return (
    <>
      <PageHeading
        eyebrow={installationBrand.name}
        title={exportsOnly ? t("exportsTitle") : t("title")}
        description={t(exportsOnly ? "exportDescription" : "description")}
        action={
          canManageCustomer ? (
            <Button
              onClick={() => {
                setRegister(true);
                setSaved(false);
              }}
            >
              <Plus size={18} aria-hidden="true" />
              {t("register")}
            </Button>
          ) : !exportsOnly &&
            scope === "personal" &&
            submission.isSuccess &&
            submission.data.can_submit_invoice ? (
            <Button asChild>
              <Link to={`${financeRoots.personal}?invoice=new`}>
                <Plus size={18} aria-hidden="true" />
                {t("submitOwnInvoice")}
              </Link>
            </Button>
          ) : undefined
        }
      />
      {!exportsOnly &&
        scope === "company" &&
        portalInternalEdition &&
        online && (
          <Suspense fallback={<Loading />}>
            <CompanyInvoiceIntake />
          </Suspense>
        )}
      {exportsOnly &&
        (scope === "company" ? (
          <CompanySpendingExports actor={actor} boundary={boundary} />
        ) : (
          <Suspense fallback={<Loading />}>
            <FinanceExportReports scope={scope} exportsOnly />
          </Suspense>
        ))}
      {exportsOnly && (
        <Suspense fallback={<Loading />}>
          <FinanceAnalyticsExports scope={scope} />
        </Suspense>
      )}
      {exportsOnly &&
        scope === "staff" &&
        (access.data.can_manage_customer_invoices ||
          access.data.can_export_all_lecturers) && (
          <div className="accounting-export-section">
            <SettlementJournalButton
              key={`${actor}:${access.data.can_manage_customer_invoices}:${access.data.can_export_all_lecturers}`}
            />
          </div>
        )}
      {exportsOnly && <h2>{t("invoiceExportsTitle")}</h2>}
      <p className="accounting-hint">{t("original")}</p>
      {exportsOnly && <p className="accounting-hint">{t("taxUnknown")}</p>}
      {scope !== "personal" && (
        <div className="accounting-toolbar">
          <label
            className="accounting-source-label"
            htmlFor="accounting-source"
          >
            {t("source")}
          </label>
          <select
            id="accounting-source"
            value={source}
            disabled={exportRecords.isPending}
            onChange={(e) => {
              setSource(e.target.value as AccountingSource);
              setSelected([]);
              setSnapshot(null);
              setSaved(false);
            }}
          >
            {(sources.includes(source) ? sources : [source, ...sources]).map(
              (item) => (
                <option
                  key={item}
                  value={item}
                  disabled={!sources.includes(item)}
                >
                  {t(item)}
                </option>
              ),
            )}
          </select>
          <div className="accounting-toolbar-actions">
            <Button
              variant="secondary"
              onClick={() => {
                retry.clear();
                setSnapshot(null);
                void client.invalidateQueries({
                  queryKey: accountingKeys.all(actor),
                });
              }}
            >
              {t("refresh")}
            </Button>
          </div>
        </div>
      )}
      {!online && <Notice kind="error">{t("offline")}</Notice>}
      {saved && <Notice>{t("saved")}</Notice>}
      {(exportRecords.isError || downloadFailed || pdf.isError) && (
        <Notice kind="error">{t("error")}</Notice>
      )}
      {exportsOnly && (
        <>
          <p className="accounting-hint">{t("selectHint")}</p>
          <p role="status">{t("selectedCount", { count: selected.length })}</p>
          <div className="accounting-actions">
            <Button
              disabled={
                !online ||
                !sourceAllowed ||
                invoicesFailed ||
                !selected.length ||
                exportRecords.isPending
              }
              onClick={() => exportInvoices("json")}
            >
              <Download size={18} aria-hidden="true" />
              {t("exportJson")}
            </Button>
            <Button
              variant="secondary"
              disabled={
                !online ||
                !sourceAllowed ||
                invoicesFailed ||
                !selected.length ||
                exportRecords.isPending
              }
              onClick={() => exportInvoices("csv")}
            >
              {t("exportCsv")}
            </Button>
          </div>
        </>
      )}
      {exportsOnly && snapshot && sourceAllowed && !invoicesFailed && (
        <Notice>
          <span>
            {t("exportReady", {
              id: snapshot.id,
              count: snapshot.count,
            })}
          </span>
          <p className="accounting-metadata">
            {t("hash")}: {snapshot.sha256}
          </p>
        </Notice>
      )}
      <div className="accounting-grid">
        {!sourceAllowed ? (
          <ErrorState retry={() => void access.refetch()} />
        ) : invoices.isPending ? (
          <Loading />
        ) : invoicesFailed ? (
          <ErrorState retry={() => void invoices.refetch()} />
        ) : !rows.length ? (
          <p>{t("empty")}</p>
        ) : (
          rows.map((i) => (
            <article className="accounting-card" key={i.id}>
              <h2>{i.number}</h2>
              <p>{i.organisation_name ?? i.assignments[0]?.customer_name}</p>
              {exportsOnly && (
                <label className="accounting-pick">
                  <input
                    type="checkbox"
                    checked={selected.includes(i.id)}
                    disabled={
                      exportRecords.isPending ||
                      (!selected.includes(i.id) && selected.length >= 100)
                    }
                    onChange={(e) =>
                      setSelected((ids) =>
                        e.target.checked
                          ? [...ids, i.id]
                          : ids.filter((id) => id !== i.id),
                      )
                    }
                  />
                  <span>{t("select", { number: i.number })}</span>
                </label>
              )}
              <dl>
                <dt>{t("total")}</dt>
                <dd>
                  {i.recorded_total} {i.currency}
                </dd>
                <dt>{t("paid")}</dt>
                <dd>
                  {i.paid_total} {i.currency}
                </dd>
                <dt>
                  {t(
                    i.kind === "customer_invoice"
                      ? "originalInvoiceOutstanding"
                      : "outstanding",
                  )}
                </dt>
                <dd>
                  {i.outstanding_total} {i.currency}
                </dd>
                <dt>{t("issued")}</dt>
                <dd>{i.issued_on}</dd>
                <dt>{t("due")}</dt>
                <dd>{i.due_on}</dd>
                <dt>
                  {t(
                    i.kind === "customer_invoice"
                      ? "originalInvoiceStatus"
                      : "status",
                  )}
                </dt>
                <dd>
                  {t(
                    i.status !== "paid"
                      ? i.status
                      : i.recorded_total === "0.00"
                        ? "creditedStatus"
                        : "paidStatus",
                  )}
                </dd>
              </dl>
              {!exportsOnly && (
                <div className="accounting-actions">
                  <Button
                    variant="secondary"
                    disabled={!online || pdf.isPending}
                    onClick={() => pdf.mutate(i)}
                  >
                    {t("document")}
                  </Button>
                  {i.kind === "customer_invoice" && (
                    <Button
                      variant="secondary"
                      onClick={() => setSettlementInvoice(i)}
                    >
                      {t("customerSettlement")}
                    </Button>
                  )}
                  {i.kind === "customer_invoice" && canManageCustomer && (
                    <>
                      <Button
                        variant="secondary"
                        onClick={() => {
                          setPayment(i);
                          setSaved(false);
                        }}
                      >
                        {t("payment")}
                      </Button>
                      <Button
                        variant="secondary"
                        onClick={() => setCreditInvoice(i)}
                      >
                        {t("creditNotes")}
                      </Button>
                    </>
                  )}
                </div>
              )}
              <small>{i.assignments.map((a) => a.title).join(" · ")}</small>
              {i.kind === "customer_invoice" && i.payments.length > 0 && (
                <p className="accounting-hint">
                  {i.payments
                    .map(
                      (p) =>
                        `${p.amount} ${p.currency} · ${p.reference}${p.reverses_id ? ` · ${t("reversed")}` : ""}`,
                    )
                    .join("\n")}
                </p>
              )}
            </article>
          ))
        )}
      </div>
      {sourceAllowed &&
        (retryNext ? (
          <NextPageError
            retry={loadNextPage}
            disabled={!online || invoices.isFetching}
          />
        ) : (
          !invoicesFailed &&
          invoices.hasNextPage && (
            <Button
              variant="secondary"
              disabled={!online || invoices.isFetching}
              onClick={loadNextPage}
            >
              {t("more")}
            </Button>
          )
        ))}
      <Dialog
        open={register && canManageCustomer}
        onOpenChange={setRegister}
        title={t("register")}
        description={t("registerHint")}
      >
        {canManageCustomer && (
          <CustomerInvoiceForm
            actor={actor}
            onDone={complete}
            onDenied={() => setDenied(true)}
          />
        )}
      </Dialog>
      <Dialog
        open={
          Boolean(activeSettlement) && sourceAllowed && source === "customer"
        }
        onOpenChange={(open) => {
          if (!open) {
            setSettlementInvoice(null);
            if (requestedInvoice)
              setParams(
                (previous) => {
                  const next = new URLSearchParams(previous);
                  next.delete("customerInvoice");
                  return next;
                },
                { replace: true },
              );
          }
        }}
        title={t("customerSettlement")}
        description={t("customerSettlementHint")}
      >
        {activeSettlement && sourceAllowed && source === "customer" && (
          <CustomerSettlementPanel
            key={activeSettlement.id}
            actor={actor}
            company={scope === "company"}
            invoice={activeSettlement}
            onDenied={() => setDenied(true)}
          />
        )}
      </Dialog>
      <Dialog
        open={Boolean(creditInvoice) && canManageCustomer}
        onOpenChange={(open) => {
          if (!open) setCreditInvoice(null);
        }}
        title={t("creditNotes")}
        description={t("creditHint")}
      >
        {creditInvoice && canManageCustomer && (
          <CustomerCreditNotes
            key={creditInvoice.id}
            actor={actor}
            invoice={creditInvoice}
            onDenied={() => setDenied(true)}
          />
        )}
      </Dialog>
      <Dialog
        open={Boolean(payment) && canManageCustomer}
        onOpenChange={(open) => {
          if (!open) setPayment(null);
        }}
        title={t("payment")}
        description={t("paymentHint")}
      >
        {payment && canManageCustomer && (
          <CustomerPaymentForm
            invoice={payment}
            actor={actor}
            onDone={complete}
            onDenied={() => setDenied(true)}
          />
        )}
      </Dialog>
    </>
  );
}
