/** File a time-bound operations task for the reviewed training exception. */
import { useId, useState } from "react";
import { useMutation, useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { zonedInstant } from "../../lib/dates";
import { useDeadlineClock } from "../../lib/deadline-clock";
import { db } from "../../lib/supabase";
import { requireOnline, useOnline } from "../../lib/online";
import type { FinancePeriod } from "./finance-api";
import {
  type TrainingIssue,
  trainingEscalationSchema,
  trainingEscalationAssignees,
} from "./training-control-schema";
import "./finance.css";

export default function TrainingEscalation({
  actor,
  issue,
  period,
  zone,
  now,
  organisation,
  topic,
  close,
  refresh,
}: {
  actor: string;
  issue: TrainingIssue;
  period: FinancePeriod;
  zone: string;
  now: number;
  organisation: string;
  topic: string;
  close: () => void;
  refresh: () => void;
}) {
  const { t } = useTranslation("trainingControl");
  const id = useId();
  const [checkedAt, setCheckedAt] = useState(Date.now);
  const online = useOnline();
  const [assignee, setAssignee] = useState(actor);
  const [deadline, setDeadline] = useState("");
  const [reason, setReason] = useState("");
  const options = useQuery({
    queryKey: ["training-escalation-assignees", actor],
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("training_escalation_assignees", {}, { get: true })
        .abortSignal(signal);
      if (error) throw error;
      return trainingEscalationAssignees.parse(data);
    },
  });
  const due = deadline ? zonedInstant(deadline, zone) : null;
  const dueAt = due ? Date.parse(due) : Number.NaN;
  const validDeadline =
    dueAt > Math.max(now, checkedAt) && dueAt <= Date.parse(issue.starts_at);
  useDeadlineClock(validDeadline ? dueAt : Infinity, setCheckedAt);
  const eligibleAssignee =
    options.isSuccess && options.data.some((staff) => staff.id === assignee);
  const create = useMutation({
    mutationFn: async () => {
      requireOnline();
      const { data, error } = await db().rpc("escalate_training_issue", {
        p_run_id: issue.run_id,
        p_issue: issue.code,
        p_fingerprint: issue.fingerprint,
        p_from: period.from,
        p_until: period.until,
        p_assignee_id: assignee,
        p_due_at: due,
        p_reason: reason.trim(),
        p_organisation_id: organisation || null,
        p_topic_id: topic || null,
      });
      if (error) throw error;
      return trainingEscalationSchema.parse(data);
    },
    onSuccess: () => {
      refresh();
      close();
    },
  });
  const canSubmit = Boolean(
    online &&
    validDeadline &&
    reason.trim().length >= 3 &&
    eligibleAssignee &&
    !create.isPending,
  );
  return (
    <Dialog
      open
      title={t("escalate")}
      description={t("escalateHelp", { title: issue.title })}
      closeDisabled={create.isPending}
      onOpenChange={(open) => {
        if (!open) close();
      }}
    >
      {options.isPending && <Loading />}
      {options.isError && <ErrorState retry={() => void options.refetch()} />}
      {options.data?.length === 0 && (
        <Notice>{t("noEscalationAssignees")}</Notice>
      )}
      {Boolean(options.data?.length) && (
        <form
          className="section-stack training-escalation-form"
          onSubmit={(event) => {
            event.preventDefault();
            // Check again at submit in case a background tab delayed the timer.
            const submittedAt = Date.now();
            setCheckedAt(submittedAt);
            if (canSubmit && dueAt > submittedAt) create.mutate();
          }}
        >
          <div className="form-row">
            <Field id={`${id}-staff`} label={t("escalationAssignee")}>
              <select
                id={`${id}-staff`}
                value={eligibleAssignee ? assignee : ""}
                disabled={create.isPending}
                required
                onChange={(event) => setAssignee(event.target.value)}
              >
                <option value="">{t("selectAssignee")}</option>
                {options.data?.map((staff) => (
                  <option key={staff.id} value={staff.id}>
                    {staff.name}
                  </option>
                ))}
              </select>
            </Field>
            <Field
              id={`${id}-due`}
              label={t("escalationDue", { zone })}
              error={Boolean(deadline && !validDeadline)}
            >
              <input
                id={`${id}-due`}
                type="datetime-local"
                value={deadline}
                disabled={create.isPending}
                required
                onChange={(event) => setDeadline(event.target.value)}
              />
            </Field>
          </div>
          <Field id={`${id}-reason`} label={t("escalationReason")}>
            <textarea
              id={`${id}-reason`}
              maxLength={1000}
              rows={3}
              required
              value={reason}
              disabled={create.isPending}
              onChange={(event) => setReason(event.target.value)}
            />
          </Field>
          {deadline && !validDeadline && (
            <Notice kind="error">{t("escalationDueError")}</Notice>
          )}
          {create.isError && (
            <Notice kind="error">{t("escalationError")}</Notice>
          )}
          <div className="form-actions">
            <Button
              type="button"
              variant="secondary"
              disabled={create.isPending}
              onClick={close}
            >
              {t("cancelEscalation")}
            </Button>
            <Button type="submit" disabled={!canSubmit}>
              {t("escalate")}
            </Button>
          </div>
        </form>
      )}
    </Dialog>
  );
}
