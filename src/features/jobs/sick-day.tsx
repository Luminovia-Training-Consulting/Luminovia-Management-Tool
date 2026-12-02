import { useId, useState, type FormEvent, type MouseEvent } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { DateTime } from "luxon";
import { useNavigate } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { z } from "zod";
import { Field, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { requireOnline, useOnline } from "../../lib/online";
import { useRequestKey } from "../../lib/request-key";
import { db } from "../../lib/supabase";
import type { Claim } from "../../lib/types";
import { refreshJobState } from "./lifecycle-api";
import "./sick-day-i18n";

const receipt = z.object({
  job_id: z.uuid(),
  released_sessions: z.number().int().positive(),
  teaching_date: z.iso.date(),
});

function upcomingTeachingDays(
  claim: Claim,
  zone: string,
  language: string,
  now: number,
) {
  const days = new Map<string, { id: string; label: string }>();
  for (const session of claim.assignment_sessions) {
    if (session.released_at || !(Date.parse(session.starts_at) > now)) continue;
    const local = DateTime.fromISO(session.starts_at, { zone });
    const date = local.toISODate();
    if (date && !days.has(date))
      days.set(date, {
        id: session.id,
        label: local.setLocale(language).toLocaleString(DateTime.DATE_HUGE),
      });
  }
  return days;
}

function currentTeachingDays(claim: Claim, zone: string, language: string) {
  const now = Date.now();
  return { now, days: upcomingTeachingDays(claim, zone, language, now) };
}

export function JobSickDay({ claim, zone }: { claim: Claim; zone: string }) {
  const { t, i18n } = useTranslation("sickDay");
  const navigate = useNavigate();
  const client = useQueryClient();
  const online = useOnline();
  const dayId = useId();
  const retry = useRequestKey();
  const [trigger, setTrigger] = useState<HTMLButtonElement | null>(null);
  const [dialogOpen, setDialogOpen] = useState(false);
  const [now, setNow] = useState(Date.now);
  const [selected, setSelected] = useState("");
  const days = upcomingTeachingDays(claim, zone, i18n.language, now);
  const dates = [...days.keys()].sort();
  const session = days.get(selected);
  const report = useMutation({
    mutationFn: async (sessionId: string) => {
      requireOnline();
      const { data, error } = await db().rpc("report_assignment_sick_day", {
        p_claim_id: claim.id,
        p_session_id: sessionId,
        p_request_id: retry.forInput(sessionId),
      });
      if (error) throw error;
      return receipt.parse(data);
    },
    onSuccess: () => {
      void refreshJobState(client);
      navigate("/jobs", { state: { sickDayReleased: true } });
    },
  });

  const needsReview =
    report.error &&
    "message" in report.error &&
    report.error.message === "emergency_financial_review_required";

  function open(event: MouseEvent<HTMLButtonElement>) {
    setTrigger(event.currentTarget);
    const { now: openedAt, days: available } = currentTeachingDays(
      claim,
      zone,
      i18n.language,
    );
    setNow(openedAt);
    setDialogOpen(true);
    setSelected([...available.keys()].sort()[0] ?? "");
    report.reset();
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!session || !online || report.isPending) return;
    const { now: submittedAt, days: available } = currentTeachingDays(
      claim,
      zone,
      i18n.language,
    );
    if (available.get(selected)?.id !== session.id) {
      report.reset();
      setNow(submittedAt);
      setSelected("");
      return;
    }
    report.mutate(session.id);
  }

  if (!dates.length && !dialogOpen) return null;
  return (
    <>
      <Button
        type="button"
        variant="secondary"
        disabled={!online}
        onClick={open}
      >
        {t("report")}
      </Button>
      <Dialog
        open={dialogOpen}
        title={t("report")}
        description={t("help")}
        returnFocusTo={trigger}
        closeDisabled={report.isPending}
        onOpenChange={(value) => {
          if (!value && !report.isPending) setDialogOpen(false);
        }}
      >
        <form className="job-life-form" onSubmit={submit}>
          {dates.length ? (
            <Field id={dayId} label={t("day")}>
              <select
                id={dayId}
                value={session ? selected : ""}
                disabled={report.isPending}
                onChange={(event) => setSelected(event.target.value)}
              >
                <option value="" disabled>
                  {t("chooseDay")}
                </option>
                {dates.map((date) => (
                  <option key={date} value={date}>
                    {days.get(date)?.label}
                  </option>
                ))}
              </select>
            </Field>
          ) : (
            <Notice>{t("noUpcomingDays")}</Notice>
          )}
          {report.isError && (
            <Notice kind="error">
              {t(needsReview ? "financialReview" : "failed")}
            </Notice>
          )}
          <div className="form-actions">
            <Button
              type="submit"
              disabled={!session || !online || report.isPending}
            >
              {t("confirm")}
            </Button>
            <Button
              type="button"
              variant="ghost"
              disabled={report.isPending}
              onClick={() => setDialogOpen(false)}
            >
              {t("cancel")}
            </Button>
          </div>
        </form>
      </Dialog>
    </>
  );
}
