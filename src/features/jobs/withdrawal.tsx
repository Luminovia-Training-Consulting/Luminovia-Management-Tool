/** Requests retain their retry identity, and never release assignments optimistically. */
import { useRequestKey } from "../../lib/request-key";
import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { useAuth } from "../auth/auth-context";
import { useOnline } from "../../lib/online";
import { dateTime } from "../../lib/dates";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { refreshJobState } from "./lifecycle-api";
import {
  requestWithdrawal,
  reviewWithdrawal,
  withdrawalsQuery,
} from "./withdrawal-api";
import "./withdrawal-i18n";

type Action =
  | { kind: "request"; id: string }
  | { kind: "approve"; id: string }
  | { kind: "reject"; id: string };

/** Show own withdrawals and authorized reviews; retain draft and retry state until confirmation. */
export function JobWithdrawalPanel({
  jobId,
  zone,
  compact = false,
}: {
  jobId: string;
  zone: string;
  compact?: boolean;
}) {
  const actor = useAuth().session!.user.id;
  const { t, i18n } = useTranslation("withdrawal");
  const online = useOnline();
  const client = useQueryClient();
  const query = useQuery(withdrawalsQuery(actor, jobId));
  const [action, setAction] = useState<Action | null>(null);
  const [reason, setReason] = useState("");
  const retry = useRequestKey();
  const change = useMutation({
    mutationFn: async ({
      action: chosen,
      reason: text,
    }: {
      action: Action;
      reason: string;
    }) => {
      const signature = JSON.stringify({ chosen, text });
      const retryId = retry.forInput(signature);
      return chosen.kind === "request"
        ? requestWithdrawal(chosen.id, text, retryId)
        : reviewWithdrawal(chosen.id, chosen.kind === "approve", text, retryId);
    },
    onSuccess: async () => {
      setAction(null);
      void refreshJobState(client);
      // The current case determines whether this action is still available.
      await query.refetch({ cancelRefetch: false });
    },
    onError: (_error, values) =>
      values.action.kind === "request"
        ? query.refetch().then(() => undefined)
        : undefined,
  });
  const open = (chosen: Action) => {
    setAction(chosen);
    setReason("");
    retry.clear();
    change.reset();
    if (chosen.kind === "request") void query.refetch();
  };
  // Synthetic/non-resource IDs do not issue a protected query.
  if (!query.isEnabled) return null;
  if (query.isPending) return <Loading />;
  if (query.isError) return <ErrorState retry={() => void query.refetch()} />;
  if (!query.data.claims.length && !query.data.items.length) return null;
  const selectedClaim =
    action?.kind === "request"
      ? query.data.claims.find(({ claim_id }) => claim_id === action.id)
      : undefined;
  const requiresApproval = selectedClaim?.requires_approval ?? false;
  const required = action?.kind !== "request" || requiresApproval;
  const canSubmit =
    online &&
    !change.isPending &&
    (action?.kind !== "request" ||
      (!query.isFetching && selectedClaim?.can_withdraw)) &&
    (required
      ? reason.trim().length >= 5
      : reason.trim().length === 0 || reason.trim().length >= 5);
  const ownStarts = new Map(
    query.data.claims.map((claim) => [claim.claim_id, claim.starts_at]),
  );
  const firstSession = (start: string | null) =>
    start && (
      <p>
        {t("firstSession", { start: dateTime(start, i18n.language, zone) })}
      </p>
    );
  const content = (
    <>
      <p>{t("help")}</p>
      {!online && <Notice>{t("offline")}</Notice>}
      {query.data.claims
        .filter((claim) => claim.can_withdraw)
        .map((claim) => (
          <div key={claim.claim_id}>
            {firstSession(claim.starts_at)}
            <Button
              variant="secondary"
              disabled={!online || change.isPending}
              onClick={() =>
                open({
                  kind: "request",
                  id: claim.claim_id,
                })
              }
            >
              {t(claim.requires_approval ? "request" : "withdraw")}
            </Button>
          </div>
        ))}
      <ol className="job-life-history">
        {query.data.items.map((item) => (
          <li key={item.id}>
            <strong>{item.lecturer_name}</strong>
            <p>{t(item.status)}</p>
            <small>{dateTime(item.created_at, i18n.language, zone)}</small>
            {item.status === "pending" && item.lecturer_id === actor && (
              <>
                {firstSession(ownStarts.get(item.claim_id) ?? null)}
                <p>{t("ownPending")}</p>
              </>
            )}
            {item.reason && <p className="preserve-text">{item.reason}</p>}
            {item.review_reason && (
              <p className="preserve-text">
                {t("decisionReason")}: {item.review_reason}
              </p>
            )}
            {item.can_review && (
              <div className="job-life-actions">
                <Button
                  disabled={!online || change.isPending}
                  onClick={() => open({ kind: "approve", id: item.id })}
                >
                  {t("approve")}
                </Button>
                <Button
                  variant="secondary"
                  disabled={!online || change.isPending}
                  onClick={() => open({ kind: "reject", id: item.id })}
                >
                  {t("reject")}
                </Button>
              </div>
            )}
          </li>
        ))}
      </ol>
      {change.isSuccess && (
        <Notice>
          {t(
            query.data.items.find((item) => item.id === change.data.id)
              ?.status ?? change.data.status,
          )}
        </Notice>
      )}
      <Button
        variant="ghost"
        disabled={!online || query.isFetching || change.isPending}
        onClick={() => void query.refetch()}
      >
        {t("refresh")}
      </Button>
      <Dialog
        open={action !== null}
        onOpenChange={(isOpen) => {
          if (!isOpen && !change.isPending) setAction(null);
        }}
        title={t(
          action?.kind === "approve"
            ? "approve"
            : action?.kind === "reject"
              ? "reject"
              : requiresApproval
                ? "request"
                : "withdraw",
        )}
        description={t(
          action?.kind === "approve"
            ? "approveHelp"
            : action?.kind === "reject"
              ? "rejectHelp"
              : requiresApproval
                ? "requestHelp"
                : "directHelp",
        )}
      >
        <form
          className="job-life-form"
          onSubmit={(event) => {
            event.preventDefault();
            if (action && canSubmit)
              change.mutate({ action, reason: reason.trim() });
          }}
        >
          {action?.kind === "request" && <p>{t("boundary")}</p>}
          <Field
            id="withdrawal-reason"
            label={t(
              action?.kind === "request"
                ? required
                  ? "reason"
                  : "optionalReason"
                : "decisionReason",
            )}
          >
            <textarea
              id="withdrawal-reason"
              value={reason}
              required={required}
              minLength={required ? 5 : undefined}
              maxLength={1000}
              disabled={change.isPending}
              onChange={(event) => setReason(event.target.value)}
            />
          </Field>
          <Button disabled={!canSubmit}>
            {t(
              action?.kind === "approve"
                ? "approve"
                : action?.kind === "reject"
                  ? "reject"
                  : requiresApproval
                    ? "submit"
                    : "confirm",
            )}
          </Button>
          {change.isError && (
            <Notice kind="error">
              {t(
                "code" in change.error && change.error.code === "PZ002"
                  ? "chatOriginBlocked"
                  : "failed",
              )}
            </Notice>
          )}
        </form>
      </Dialog>
    </>
  );
  // Keep decisions and pending requests visible even in the compact action block.
  return compact ? (
    <details
      className="job-withdrawal-details"
      open={query.data.items.length > 0 || undefined}
    >
      <summary>{t("heading")}</summary>
      {content}
    </details>
  ) : (
    <section className="panel job-lifecycle" aria-label={t("heading")}>
      <h2>{t("heading")}</h2>
      {content}
    </section>
  );
}
