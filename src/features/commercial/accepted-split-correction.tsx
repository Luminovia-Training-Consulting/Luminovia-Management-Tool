/**
 * Inline correction editor for confirmed single-seat assignments.
 * Gross customer fees remain locked on the backend; staff adjust lecturer net
 * directly or via a target platform share (percent or fixed amount) through
 * job_direct_edit_snapshot + apply_job_direct_edit.
 */
import { type FormEvent, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { useAuth } from "../auth/auth-context";
import { useRequestKey } from "../../lib/request-key";
import { db } from "../../lib/supabase";
import { money } from "../../lib/dates";
import { useOnline } from "../../lib/online";
import { Button } from "../../components/ui/button";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import {
  jobEditReceiptSchema,
  jobEditSnapshotSchema,
  type JsonJobSnapshot,
} from "../json-planning/contracts";
import { lifecycleQuery } from "../jobs/lifecycle-api";
import { jobDetailQuery } from "../jobs/discovery-api";
import { commissionKeys, commissionReportJobQuery } from "./commission-api";
import "./platform-i18n";

type SplitMode = "net" | "platform_percent" | "platform_fixed";

function parseCents(raw: string): number | null {
  const normalized = raw.trim().replace(",", ".");
  if (!/^\d+(?:\.\d{1,2})?$/.test(normalized)) return null;
  const value = Math.round(Number(normalized) * 100);
  return Number.isSafeInteger(value) ? value : null;
}

function errorCode(error: unknown): string {
  if (!error || typeof error !== "object") return "";
  if ("code" in error && typeof error.code === "string") return error.code;
  return "";
}

function snapshotNumber(snapshot: JsonJobSnapshot, key: string): number | null {
  const value = snapshot.fields[key];
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

function snapshotString(snapshot: JsonJobSnapshot, key: string): string {
  const value = snapshot.fields[key];
  return typeof value === "string" ? value : "";
}

function SplitCorrectionForm({
  actor,
  jobId,
  snapshot,
  onCancel,
  onSaved,
}: {
  actor: string;
  jobId: string;
  snapshot: JsonJobSnapshot;
  onCancel: () => void;
  onSaved: () => void;
}) {
  const { t, i18n } = useTranslation("platform");
  const online = useOnline();
  const client = useQueryClient();
  const request = useRequestKey();
  const currency =
    snapshot.compensation_cap?.currency ??
    (snapshotString(snapshot, "currency") || "EUR");
  const rateUnit = snapshotString(snapshot, "rate_unit") || "fixed_total";
  const fixedTotal = rateUnit === "fixed_total";
  const grossRate =
    snapshot.compensation_cap?.amount ??
    snapshotNumber(snapshot, "gross_amount");
  const grossTotal =
    snapshot.compensation_cap?.total_amount ??
    snapshotNumber(snapshot, "gross_total_amount");
  const currentNetRate = snapshotNumber(snapshot, "amount");
  const currentNetTotal = snapshotNumber(snapshot, "total_amount");
  const grossRateCents = grossRate != null ? Math.round(grossRate * 100) : null;
  const grossTotalCents =
    grossTotal != null ? Math.round(grossTotal * 100) : null;

  const [mode, setMode] = useState<SplitMode>("net");
  const [netRateInput, setNetRateInput] = useState(
    currentNetRate != null ? currentNetRate.toFixed(2) : "",
  );
  const [netTotalInput, setNetTotalInput] = useState(
    currentNetTotal != null ? currentNetTotal.toFixed(2) : "",
  );
  const [percentInput, setPercentInput] = useState(() => {
    if (grossTotalCents && grossTotalCents > 0 && currentNetTotal != null) {
      const share = grossTotalCents - Math.round(currentNetTotal * 100);
      return ((share / grossTotalCents) * 100).toFixed(2);
    }
    return "";
  });
  const [fixedShareInput, setFixedShareInput] = useState(() => {
    if (grossTotalCents != null && currentNetTotal != null) {
      return (
        (grossTotalCents - Math.round(currentNetTotal * 100)) /
        100
      ).toFixed(2);
    }
    return "";
  });
  const [reason, setReason] = useState("");
  const [validationError, setValidationError] = useState<string | null>(null);

  let computedRateCents: number | null = null;
  let computedTotalCents: number | null = null;

  if (grossRateCents != null && grossTotalCents != null) {
    if (mode === "net") {
      const totalCents = parseCents(netTotalInput);
      const rateCents = fixedTotal ? totalCents : parseCents(netRateInput);
      computedRateCents = rateCents;
      computedTotalCents = totalCents;
    } else if (mode === "platform_percent") {
      const pct = Number(percentInput.trim().replace(",", "."));
      if (
        percentInput.trim() !== "" &&
        Number.isFinite(pct) &&
        pct >= 0 &&
        pct < 100
      ) {
        const totalShare = Math.round((grossTotalCents * pct) / 100);
        const rateShare = Math.round((grossRateCents * pct) / 100);
        computedTotalCents = grossTotalCents - totalShare;
        computedRateCents = fixedTotal
          ? computedTotalCents
          : grossRateCents - rateShare;
      }
    } else {
      const shareCents = parseCents(fixedShareInput);
      if (shareCents != null && grossTotalCents > 0) {
        computedTotalCents = grossTotalCents - shareCents;
        computedRateCents = fixedTotal
          ? computedTotalCents
          : Math.round((grossRateCents * computedTotalCents) / grossTotalCents);
      }
    }
  }

  const validRange =
    grossRateCents != null &&
    grossTotalCents != null &&
    computedRateCents != null &&
    computedTotalCents != null &&
    computedRateCents > 0 &&
    computedTotalCents > 0 &&
    computedRateCents <= grossRateCents &&
    computedTotalCents <= grossTotalCents &&
    (!fixedTotal || computedRateCents === computedTotalCents);

  const trimmedReason = reason.trim();
  const validReason = trimmedReason.length >= 5 && trimmedReason.length <= 2000;

  const save = useMutation({
    mutationFn: async () => {
      if (!validRange || !validReason) throw new Error("validation");
      const payload = fixedTotal
        ? {
            amount: computedTotalCents! / 100,
            total_amount: computedTotalCents! / 100,
          }
        : {
            amount: computedRateCents! / 100,
            total_amount: computedTotalCents! / 100,
          };
      const signature = JSON.stringify([
        jobId,
        snapshot.version,
        payload,
        trimmedReason,
      ]);
      const { data, error } = await db().rpc("apply_job_direct_edit", {
        p_job_id: jobId,
        p_expected_version: snapshot.version,
        p_request_id: request.forInput(signature),
        p_payload: payload,
        p_reason: trimmedReason,
      });
      if (error) throw error;
      return jobEditReceiptSchema.parse(data);
    },
    onSuccess: async () => {
      request.clear();
      await Promise.all([
        client.invalidateQueries({
          queryKey: commissionReportJobQuery(actor, jobId).queryKey,
        }),
        client.invalidateQueries({ queryKey: commissionKeys.report(actor) }),
        client.invalidateQueries({
          queryKey: lifecycleQuery(actor, jobId).queryKey,
        }),
        client.invalidateQueries({
          queryKey: jobDetailQuery(actor, jobId).queryKey,
        }),
        client.invalidateQueries({
          queryKey: ["job-direct-edit-snapshot", actor, jobId],
        }),
      ]);
      onSaved();
    },
  });

  if (
    !snapshot.can_edit_compensation ||
    !snapshot.assignment_id ||
    grossRateCents == null ||
    grossTotalCents == null
  ) {
    return (
      <div className="section-stack">
        <Notice>{t("splitCorrectionUnavailable")}</Notice>
        <Button type="button" variant="secondary" onClick={onCancel}>
          {t("splitCorrectionCancel")}
        </Button>
      </div>
    );
  }

  const handleSubmit = (event: FormEvent) => {
    event.preventDefault();
    if (!validRange) {
      setValidationError("splitCorrectionInvalidRange");
      return;
    }
    if (!validReason) {
      setValidationError("splitCorrectionInvalidReason");
      return;
    }
    setValidationError(null);
    save.mutate();
  };

  const code = errorCode(save.error);
  const errorKey =
    code === "PT409" || code === "40001" || code === "409"
      ? "splitCorrectionConflict"
      : code === "22023"
        ? "splitCorrectionBadRequest"
        : code === "42501"
          ? "splitCorrectionDenied"
          : "priceFailed";
  const previewPlatformCents =
    computedTotalCents != null ? grossTotalCents - computedTotalCents : null;

  return (
    <form className="section-stack" noValidate onSubmit={handleSubmit}>
      <h3>{t("splitCorrectionTitle")}</h3>
      <p className="muted commercial-small">
        {t("splitCorrectionGrossLocked")}
      </p>
      <div className="page-actions" role="group">
        {(
          [
            ["net", "splitCorrectionModeNet"],
            ["platform_percent", "splitCorrectionModePercent"],
            ["platform_fixed", "splitCorrectionModeFixed"],
          ] as const
        ).map(([value, labelKey]) => (
          <Button
            key={value}
            type="button"
            size="sm"
            variant={mode === value ? "default" : "secondary"}
            aria-pressed={mode === value}
            disabled={save.isPending}
            onClick={() => {
              setMode(value);
              setValidationError(null);
            }}
          >
            {t(labelKey)}
          </Button>
        ))}
      </div>
      {mode === "net" ? (
        <div className="form-row">
          {!fixedTotal && (
            <Field
              id="split-correction-net-rate"
              label={t("splitCorrectionNetRate", { currency })}
            >
              <input
                id="split-correction-net-rate"
                inputMode="decimal"
                value={netRateInput}
                disabled={save.isPending}
                onChange={(event) => setNetRateInput(event.target.value)}
              />
            </Field>
          )}
          <Field
            id="split-correction-net-total"
            label={t("splitCorrectionNetTotal", { currency })}
          >
            <input
              id="split-correction-net-total"
              inputMode="decimal"
              value={netTotalInput}
              disabled={save.isPending}
              onChange={(event) => setNetTotalInput(event.target.value)}
            />
          </Field>
        </div>
      ) : mode === "platform_percent" ? (
        <Field
          id="split-correction-platform-percent"
          label={t("splitCorrectionPlatformPercent")}
        >
          <input
            id="split-correction-platform-percent"
            inputMode="decimal"
            value={percentInput}
            disabled={save.isPending}
            onChange={(event) => setPercentInput(event.target.value)}
          />
        </Field>
      ) : (
        <Field
          id="split-correction-platform-fixed"
          label={t("splitCorrectionPlatformFixed", { currency })}
        >
          <input
            id="split-correction-platform-fixed"
            inputMode="decimal"
            value={fixedShareInput}
            disabled={save.isPending}
            onChange={(event) => setFixedShareInput(event.target.value)}
          />
        </Field>
      )}
      <dl className="commercial-preview" aria-live="polite">
        <div>
          <dt>{t("splitCorrectionPreviewGross")}</dt>
          <dd>{money(grossTotalCents / 100, currency, i18n.language)}</dd>
        </div>
        <div>
          <dt>{t("splitCorrectionPreviewPlatform")}</dt>
          <dd>
            {previewPlatformCents != null && validRange
              ? money(previewPlatformCents / 100, currency, i18n.language)
              : "—"}
          </dd>
        </div>
        <div>
          <dt>{t("splitCorrectionPreviewNet")}</dt>
          <dd>
            {computedTotalCents != null && validRange
              ? money(computedTotalCents / 100, currency, i18n.language)
              : "—"}
          </dd>
        </div>
      </dl>
      <Field
        id="split-correction-reason"
        label={t("splitCorrectionReason")}
        error={validationError === "splitCorrectionInvalidReason"}
      >
        <textarea
          id="split-correction-reason"
          rows={2}
          minLength={5}
          maxLength={2000}
          placeholder={t("splitCorrectionReasonPlaceholder")}
          value={reason}
          disabled={save.isPending}
          onChange={(event) => setReason(event.target.value)}
        />
      </Field>
      {validationError && <Notice kind="error">{t(validationError)}</Notice>}
      {save.isError && <Notice kind="error">{t(errorKey)}</Notice>}
      <div className="form-actions">
        <Button
          type="submit"
          disabled={!online || save.isPending || !validRange || !validReason}
        >
          {t("splitCorrectionSubmit")}
        </Button>
        <Button
          type="button"
          variant="secondary"
          disabled={save.isPending}
          onClick={onCancel}
        >
          {t("splitCorrectionCancel")}
        </Button>
      </div>
    </form>
  );
}

/** Lazy-loaded wrapper that reads the authoritative direct-edit snapshot only when opened. */
export function AcceptedSplitCorrection({ jobId }: { jobId: string }) {
  const { session } = useAuth();
  const actor = session!.user.id;
  const { t } = useTranslation("platform");
  const online = useOnline();
  const [open, setOpen] = useState(false);
  const [saved, setSaved] = useState(false);
  const snapshot = useQuery({
    queryKey: ["job-direct-edit-snapshot", actor, jobId],
    enabled: open && online,
    retry: false,
    gcTime: 0,
    queryFn: async () => {
      const { data, error } = await db().rpc("job_direct_edit_snapshot", {
        p_job_id: jobId,
      });
      if (error) throw error;
      return jobEditSnapshotSchema.parse(data);
    },
  });

  if (!open) {
    return (
      <div className="section-stack">
        {saved && <Notice kind="success">{t("splitCorrectionSaved")}</Notice>}
        <div>
          <Button
            type="button"
            variant="secondary"
            disabled={!online}
            onClick={() => {
              setSaved(false);
              setOpen(true);
            }}
          >
            {t("splitCorrectionOpen")}
          </Button>
        </div>
      </div>
    );
  }

  return (
    <div className="panel section-stack">
      {snapshot.isPending ? (
        <Loading />
      ) : snapshot.isError ? (
        <>
          {errorCode(snapshot.error) === "42501" ? (
            <Notice kind="error">{t("splitCorrectionDenied")}</Notice>
          ) : (
            <ErrorState retry={() => void snapshot.refetch()} />
          )}
          <Button
            type="button"
            variant="secondary"
            onClick={() => setOpen(false)}
          >
            {t("splitCorrectionCancel")}
          </Button>
        </>
      ) : (
        <SplitCorrectionForm
          key={`${actor}:${jobId}:${snapshot.data.version}`}
          actor={actor}
          jobId={jobId}
          snapshot={snapshot.data}
          onCancel={() => setOpen(false)}
          onSaved={() => {
            setSaved(true);
            setOpen(false);
          }}
        />
      )}
    </div>
  );
}
