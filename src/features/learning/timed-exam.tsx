import { refreshExamPreparation } from "./exam-preparation-cache";
import { weightedGradebookKey } from "./weighted-gradebook-api";
import { lazy, Suspense, useId, useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { DateTime } from "luxon";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { Field, Notice } from "../../components/common";
import { dateTime, zonedInstantForScheduleEdit } from "../../lib/dates";
import { useDeadlineClock } from "../../lib/deadline-clock";
import { requireOnline, useOnline } from "../../lib/online";
import { db } from "../../lib/supabase";
import { acceptedFiles, uploadCourseSubmission } from "../files/api";
import { courseWorkspaceKey, downloadPortalDocument } from "./api";
import { publishedExamResultsQuery, timedExamKey } from "./timed-exam-api";
import {
  examExtraMinutes,
  examScore,
  type TimedExam,
} from "./timed-exam-schema";
import { ExamTimeRemaining } from "./exam-time-remaining";
import "./timed-exam-i18n";

const ExamGradeImportPanel = lazy(() =>
  import("./exam-grade-import-panel").then((module) => ({
    default: module.ExamGradeImportPanel,
  })),
);

type ExamBody = Pick<
  TimedExam,
  "title" | "visible_from" | "starts_at" | "ends_at" | "pass_percent"
>;
const times = [
  ["visible_from", "visible"],
  ["starts_at", "starts"],
  ["ends_at", "ends"],
] as const;

type ExamDate = (typeof times)[number][0];
type ScheduleDraft = {
  version: number;
  zone: string;
  original: Pick<ExamBody, ExamDate> | null;
  title: string;
  minimum: string;
  dates: Record<ExamDate, string>;
};

/** Preserve the original instants while this reviewer edits their local minutes. */
function examScheduleDraft(
  zone: string,
  exam?: TimedExam | null,
): ScheduleDraft {
  const original = exam
    ? {
        visible_from: exam.visible_from,
        starts_at: exam.starts_at,
        ends_at: exam.ends_at,
      }
    : null;
  const local = (key: ExamDate) =>
    original
      ? DateTime.fromISO(original[key], { zone }).toFormat("yyyy-MM-dd'T'HH:mm")
      : "";
  return {
    version: exam?.version ?? 0,
    zone,
    original,
    title: exam?.title ?? "",
    minimum: String(exam?.pass_percent ?? 50),
    dates: {
      visible_from: local("visible_from"),
      starts_at: local("starts_at"),
      ends_at: local("ends_at"),
    },
  };
}

export function ExamSchedule({
  actor,
  run,
  zone,
  exam,
  ready,
}: {
  actor: string;
  run: string;
  zone: string;
  exam?: TimedExam | null;
  ready: boolean;
}) {
  const { t } = useTranslation("timedExam");
  const id = useId();
  const client = useQueryClient();
  const online = useOnline();
  const [draft, setDraft] = useState<ScheduleDraft>();
  const form = draft ?? examScheduleDraft(zone, exam);
  const reload = () =>
    client.invalidateQueries(
      { queryKey: timedExamKey(actor, run), exact: true },
      { throwOnError: true },
    );
  const save = useMutation({
    mutationFn: async (reviewed: ScheduleDraft) => {
      requireOnline();
      const { dates, original, zone, title, minimum, version } = reviewed;
      const window = Object.fromEntries(
        times.map(([key]) => [
          key,
          zonedInstantForScheduleEdit(dates[key], zone, original?.[key], zone),
        ]),
      );
      const { visible_from, starts_at, ends_at } = window;
      if (!visible_from || !starts_at || !ends_at || !minimum)
        throw new Error("invalid_exam_time");
      const input: ExamBody = {
        title,
        visible_from,
        starts_at,
        ends_at,
        pass_percent: Number(minimum),
      };
      const { data, error } = await db().rpc("save_course_exam_schedule", {
        p_run_id: run,
        p_title: input.title,
        p_visible_from: input.visible_from,
        p_starts_at: input.starts_at,
        p_ends_at: input.ends_at,
        p_pass_percent: input.pass_percent,
        p_version: version,
      });
      if (error || data !== true) throw error ?? new Error("unconfirmed");
    },
    onSuccess: async (_result, reviewed) => {
      await Promise.all([
        client.invalidateQueries({
          queryKey: timedExamKey(actor, run),
        }),
        client.invalidateQueries({ queryKey: courseWorkspaceKey(actor, run) }),
        refreshExamPreparation(client, actor, run),
      ]);
      setDraft((current) => (current === reviewed ? undefined : current));
    },
  });
  const review = useMutation({
    mutationFn: reload,
    onSuccess: () => {
      setDraft(undefined);
      save.reset();
    },
  });
  const stopped = exam?.published === true;
  const busy = save.isPending || review.isPending;
  const conflict =
    (draft !== undefined &&
      (draft.version !== (exam?.version ?? 0) || draft.zone !== zone)) ||
    (typeof save.error === "object" &&
      save.error !== null &&
      "code" in save.error &&
      save.error.code === "PT409");
  const canSave = online && !busy && !conflict && !stopped;
  if (!ready) return null;
  return (
    <form
      className="panel learning-panel"
      onSubmit={(event) => {
        event.preventDefault();
        if (canSave) save.mutate(form);
      }}
    >
      <h2>{t(stopped ? "schedule" : "title")}</h2>
      <p>
        {t("hint")} ({form.zone})
      </p>
      {stopped && <Notice>{t("published")}</Notice>}
      <Field id={id + "-name"} label={t("paperName")}>
        <input
          required
          maxLength={160}
          readOnly={stopped || busy}
          value={form.title}
          onChange={(event) => setDraft({ ...form, title: event.target.value })}
        />
      </Field>
      <div className="form-row">
        {times.map(([key, label]) => (
          <Field key={key} id={id + "-" + key} label={t(label)}>
            <input
              required
              type="datetime-local"
              readOnly={stopped || busy}
              value={form.dates[key]}
              onChange={(event) =>
                setDraft({
                  ...form,
                  dates: { ...form.dates, [key]: event.target.value },
                })
              }
            />
          </Field>
        ))}
        <Field id={id + "-pass"} label={t("pass")}>
          <input
            required
            type="number"
            min={0}
            max={100}
            step={1}
            readOnly={stopped || busy}
            value={form.minimum}
            onChange={(event) =>
              setDraft({ ...form, minimum: event.target.value })
            }
          />
        </Field>
      </div>
      {!stopped && <Button disabled={!canSave}>{t("save")}</Button>}
      {conflict && (
        <Notice kind="error">
          <p>{t("scheduleConflict")}</p>
          <Button
            type="button"
            variant="secondary"
            disabled={!online || busy}
            onClick={() => review.mutate()}
          >
            {t("reloadSchedule")}
          </Button>
        </Notice>
      )}
      {(review.isError || (save.isError && !conflict)) && (
        <Notice kind="error">
          {t(
            save.error instanceof Error &&
              save.error.message === "invalid_exam_time"
              ? "invalidScheduleTime"
              : "failed",
          )}
        </Notice>
      )}
      {!draft && save.isSuccess && <Notice>{t("saved")}</Notice>}
    </form>
  );
}

/** Only course managers see the currently enrolled candidates and time revisions. */
export function ExamTimeAllowance({
  actor,
  run,
  exam,
}: {
  actor: string;
  run: string;
  exam: TimedExam;
}) {
  const { t } = useTranslation("timedExam");
  const id = useId();
  const [learner, setLearner] = useState("");
  const candidates = exam.rows.filter((row) => row.time_allowance);
  const selected = candidates.find((row) => row.participant_id === learner);
  if (!exam.can_set_extra_time || !candidates.length) return null;
  return (
    <section className="panel learning-panel" aria-labelledby={id + "-title"}>
      <h2 id={id + "-title"}>{t("extraTime")}</h2>
      <p>{t("extraTimeHint")}</p>
      <Field id={id + "-learner"} label={t("extraTimeLearner")}>
        <select
          value={selected?.participant_id ?? ""}
          onChange={(event) => setLearner(event.target.value)}
        >
          <option value="">{t("extraTimeSelect")}</option>
          {candidates.map((row) => (
            <option key={row.participant_id} value={row.participant_id}>
              {row.name}
            </option>
          ))}
        </select>
      </Field>
      {selected?.time_allowance && (
        <ExamTimeAllowanceForm
          key={selected.participant_id}
          actor={actor}
          run={run}
          learner={selected.participant_id}
          allowance={selected.time_allowance}
        />
      )}
    </section>
  );
}

/** Preserve a draft on background refresh, show conflicts and retry from the reviewed revision. */
function ExamTimeAllowanceForm({
  actor,
  run,
  learner,
  allowance,
}: {
  actor: string;
  run: string;
  learner: string;
  allowance: { extra_minutes: number; revision: number };
}) {
  const { t } = useTranslation("timedExam");
  const id = useId();
  const cache = useQueryClient();
  const online = useOnline();
  const [draft, setDraft] = useState<{ minutes: string; version: number }>();
  const refresh = () =>
    cache.invalidateQueries({ queryKey: timedExamKey(actor, run) });
  const save = useMutation({
    mutationFn: async ({
      minutes,
      version,
    }: {
      minutes: number;
      version: number;
    }) => {
      requireOnline();
      const { data, error } = await db().rpc("set_course_exam_extra_time", {
        p_run_id: run,
        p_participant_id: learner,
        p_extra_minutes: minutes,
        p_expected_revision: version,
      });
      if (error || typeof data !== "number")
        throw error ?? new Error("Unconfirmed exam allowance");
    },
    onSuccess: async () => {
      await refresh();
      setDraft(undefined);
    },
  });
  const conflict =
    draft &&
    (draft.version !== allowance.revision ||
      (typeof save.error === "object" &&
        save.error !== null &&
        "code" in save.error &&
        save.error.code === "PT409"));
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        if (!draft || !draft.minutes || !online || conflict || save.isPending)
          return;
        const minutes = examExtraMinutes.safeParse(Number(draft.minutes));
        if (minutes.success)
          save.mutate({ minutes: minutes.data, version: draft.version });
      }}
    >
      <Field id={id} label={t("extraTimeMinutes")}>
        <input
          type="number"
          min={0}
          max={480}
          step={1}
          required
          disabled={save.isPending}
          value={draft?.minutes ?? allowance.extra_minutes}
          onChange={(event) =>
            setDraft({
              minutes: event.target.value,
              version: draft?.version ?? allowance.revision,
            })
          }
        />
      </Field>
      <div className="form-actions">
        <Button
          type="submit"
          disabled={!online || !draft || Boolean(conflict) || save.isPending}
        >
          {t("saveExtraTime")}
        </Button>
        {conflict && (
          <Button
            type="button"
            variant="secondary"
            disabled={!online}
            onClick={async () => {
              await refresh();
              setDraft(undefined);
              save.reset();
            }}
          >
            {t("reloadExtraTime")}
          </Button>
        )}
      </div>
      {conflict && <Notice kind="error">{t("extraTimeConflict")}</Notice>}
      {!conflict && save.isError && <Notice kind="error">{t("failed")}</Notice>}
      {!draft && save.isSuccess && <Notice>{t("saved")}</Notice>}
    </form>
  );
}

export function LearnerExam({
  actor,
  run,
  zone,
  exam,
  now,
}: {
  actor: string;
  run: string;
  zone: string;
  exam: TimedExam;
  now: number;
}) {
  const { t, i18n } = useTranslation("timedExam");
  const id = useId();
  const online = useOnline();
  const client = useQueryClient();
  const [file, setFile] = useState<{ bytes: File; clientId: string } | null>(
    null,
  );
  const [prepared, setPrepared] = useState<string>();
  const [receipt, setReceipt] = useState<string>();
  const [confirmation, setConfirmation] = useState<string | null>(null);
  const [observed, setObserved] = useState(Date.now);
  const refresh = () =>
    client.invalidateQueries({ queryKey: timedExamKey(actor, run) });
  const upload = useMutation({
    mutationFn: (selected: NonNullable<typeof file>) =>
      uploadCourseSubmission(selected.bytes, run, selected.clientId, true),
    onSuccess: (document) => {
      if (document.status !== "clean" || !document.current_version_id)
        throw new Error("unconfirmed");
      setPrepared(document.current_version_id);
      return refresh();
    },
  });
  const submit = useMutation({
    mutationFn: async (version: string) => {
      requireOnline();
      const { data, error } = await db().rpc("submit_course_exam", {
        p_run_id: run,
        p_version_id: version,
      });
      if (error || typeof data !== "string")
        throw error ?? new Error("unconfirmed");
      return data;
    },
    onSuccess: (submitted) => {
      setReceipt(submitted);
      setConfirmation(null);
      setFile(null);
      return refresh();
    },
  });
  const ready = prepared ?? exam.draft?.version_id;
  const submitted = receipt ?? exam.submitted_at;
  const busy = upload.isPending || submit.isPending;
  const deadline = exam.learner_ends_at ?? exam.ends_at;
  const end = Date.parse(deadline);
  const clock = Math.max(now, observed);
  const closed = exam.published || clock >= end;
  const available = online && exam.open && exam.can_submit && !closed;
  // Match the visible minute countdown and close the form at the exact deadline,
  // even when a fresh exam or workspace response is still in flight.
  const remainingMinutes = Math.ceil((end - clock) / 60_000);
  useDeadlineClock(
    available && !submitted ? end - (remainingMinutes - 1) * 60_000 : Infinity,
    setObserved,
  );
  const waiting = closed
    ? "ended"
    : !exam.open && clock < Date.parse(exam.starts_at)
      ? "upcoming"
      : exam.open && online && exam.student_paper_available === false
        ? "waitForPaper"
        : "submissionUnavailable";
  const reviewed =
    confirmation && confirmation === ready && available && !submitted;
  if (confirmation && !reviewed && !submit.isPending) setConfirmation(null);
  return (
    <section className="panel learning-panel">
      <h2>{exam.title}</h2>
      <p>
        {dateTime(exam.starts_at, i18n.language, zone)} –{" "}
        {dateTime(deadline, i18n.language, zone)} ({zone})
      </p>
      {available && !submitted && (
        <ExamTimeRemaining deadline={deadline} now={clock} />
      )}
      {submitted ? (
        <Notice>
          {t("submitted", { date: dateTime(submitted, i18n.language, zone) })}
        </Notice>
      ) : !available ? (
        <p role="status">{t(waiting)}</p>
      ) : (
        <>
          <form
            onSubmit={(event) => {
              event.preventDefault();
              if (file) upload.mutate(file);
            }}
          >
            <Field id={id} label={t("file")}>
              <input
                type="file"
                accept={acceptedFiles}
                disabled={busy}
                onChange={(event) => {
                  const bytes = event.target.files?.[0];
                  setPrepared(undefined);
                  setFile(
                    bytes ? { bytes, clientId: crypto.randomUUID() } : null,
                  );
                }}
              />
            </Field>
            <Button variant="secondary" disabled={!file || busy}>
              {t(upload.isPending ? "working" : "stage")}
            </Button>
          </form>
          {ready && !upload.isPending && (!file || prepared) && (
            <>
              <p>{t("scanReady")}</p>
              <Button
                type="button"
                disabled={busy}
                onClick={() => setConfirmation(ready)}
              >
                {t("submit")}
              </Button>
            </>
          )}
        </>
      )}
      {upload.isError && <Notice kind="error">{t("failed")}</Notice>}
      <Dialog
        open={Boolean(reviewed || (confirmation && submit.isPending))}
        onOpenChange={(open) => {
          if (!open && !submit.isPending) setConfirmation(null);
        }}
        title={t("submit")}
        description={t("scanReady")}
      >
        <Button
          disabled={submit.isPending || !reviewed}
          onClick={() => {
            if (reviewed && confirmation) submit.mutate(confirmation);
          }}
        >
          {t(submit.isPending ? "working" : "submit")}
        </Button>
        {submit.isError && <Notice kind="error">{t("failed")}</Notice>}
      </Dialog>
    </section>
  );
}

export function ExamGrades({
  actor,
  run,
  exam,
}: {
  actor: string;
  run: string;
  exam: TimedExam;
}) {
  const { t } = useTranslation("timedExam");
  const online = useOnline();
  const client = useQueryClient();
  const [draft, setDraft] = useState<{
    version: number;
    scores: Record<string, string>;
  }>();
  const [profile, setProfile] = useState<{ id: string; name: string }>();
  const [confirmVersion, setConfirmVersion] = useState<number>();
  const changes = draft?.scores ?? {};
  const scores = Object.fromEntries(
    Object.entries(changes).map(([id, value]) => [id, Number(value)]),
  );
  const invalidScores = Object.values(changes).some(
    (value) => !value || !examScore.safeParse(Number(value)).success,
  );
  const refresh = () =>
    client.invalidateQueries(
      { queryKey: timedExamKey(actor, run) },
      { throwOnError: true },
    );
  const save = useMutation({
    mutationFn: async ({
      publish,
      version,
    }: {
      publish: boolean;
      version: number;
    }) => {
      requireOnline();
      const { data, error } = await db().rpc("save_course_exam_grades", {
        p_run_id: run,
        p_scores: scores,
        p_version: version,
        p_publish: publish,
      });
      if (error || data !== true) throw error ?? new Error("unconfirmed");
    },
    onSuccess: async (_, { publish }) => {
      setConfirmVersion(undefined);
      setDraft(undefined);
      await Promise.all([
        client.invalidateQueries({
          queryKey: timedExamKey(actor, run),
          exact: !publish,
        }),
        publish &&
          client.invalidateQueries({
            queryKey: ["published-exam-results", actor],
            predicate: ({ queryKey }) =>
              queryKey[4] == null || queryKey[4] === run,
          }),
        publish &&
          client.invalidateQueries({
            queryKey: weightedGradebookKey(actor, run),
          }),
      ]);
    },
  });
  const review = useMutation({
    mutationFn: refresh,
    onSuccess: () => {
      setConfirmVersion(undefined);
      setDraft(undefined);
      save.reset();
    },
  });
  const conflict =
    (draft !== undefined && draft.version !== exam.version) ||
    (confirmVersion !== undefined && confirmVersion !== exam.version) ||
    (typeof save.error === "object" &&
      save.error !== null &&
      "code" in save.error &&
      save.error.code === "PT409");
  const download = useMutation({
    mutationFn: ({ id, name }: { id: string; name: string }) =>
      downloadPortalDocument(
        { kind: "participant_submission", id: run, version_id: id },
        name,
      ),
  });
  const writable =
    exam.can_grade && exam.grading_open && !exam.published && online;
  const busy = save.isPending || review.isPending;
  const canSave = writable && !busy && !conflict && !!draft && !invalidScores;
  const effectiveScores = exam.rows.map((row) => ({
    submitted: Boolean(row.submitted_at),
    score: scores[row.participant_id] ?? row.score,
  }));
  const hasCompleteGrades =
    effectiveScores.some(({ score }) => score !== null) &&
    effectiveScores.every(
      ({ submitted, score }) => !submitted || score !== null,
    );
  const canPublish =
    writable && !busy && !conflict && !invalidScores && hasCompleteGrades;
  const conflictNotice = (
    <Notice kind="error">
      <p>{t("gradeConflict")}</p>
      <Button
        type="button"
        variant="secondary"
        disabled={!online || busy}
        onClick={() => review.mutate()}
      >
        {t("reviewCurrentGrades")}
      </Button>
    </Notice>
  );
  const importRoster = exam.rows.filter(
    (row) => row.grade_import_eligible === true,
  );
  return (
    <section className="panel learning-panel">
      <h3>{t(exam.can_grade ? "grading" : "pdfResults")}</h3>
      {exam.published && <Notice>{t("published")}</Notice>}
      {exam.can_grade && !exam.grading_open && <p>{t("gradingWait")}</p>}
      {!exam.rows.length && (
        <p>{t(exam.can_grade ? "noGradeParticipants" : "empty")}</p>
      )}
      {conflict && confirmVersion === undefined && conflictNotice}
      <form
        onSubmit={(event: FormEvent<HTMLFormElement>) => {
          event.preventDefault();
          if (canSave) save.mutate({ publish: false, version: draft.version });
        }}
      >
        <ul className="learning-resources">
          {exam.rows.map((row) => (
            <li key={row.participant_id}>
              <Button
                type="button"
                variant="ghost"
                onClick={() =>
                  setProfile({
                    id: row.participant_id,
                    name: row.name,
                  })
                }
              >
                {row.name}
              </Button>
              {row.version_id ? (
                <Button
                  type="button"
                  variant="secondary"
                  disabled={!online || download.isPending}
                  onClick={() =>
                    download.mutate({
                      id: row.version_id!,
                      name: row.file_name ?? row.name,
                    })
                  }
                >
                  {t("downloadSubmission")}
                </Button>
              ) : (
                !row.submitted_at && <span>{t("notSubmitted")}</span>
              )}
              {writable ? (
                <Field
                  id={`score-${row.participant_id}`}
                  label={`${t("grade")} · ${row.name}`}
                >
                  <input
                    type="number"
                    min={0}
                    max={100}
                    step={1}
                    disabled={busy || conflict}
                    value={changes[row.participant_id] ?? row.score ?? ""}
                    onChange={(event) => {
                      const value = event.target.value;
                      if (!save.isIdle) save.reset();
                      setDraft((current) => {
                        const next = { ...current?.scores };
                        if (value === String(row.score ?? ""))
                          delete next[row.participant_id];
                        else next[row.participant_id] = value;
                        return Object.keys(next).length
                          ? {
                              version: current?.version ?? exam.version,
                              scores: next,
                            }
                          : undefined;
                      });
                    }}
                  />
                </Field>
              ) : (
                row.score !== null && <span>{row.score}%</span>
              )}
            </li>
          ))}
        </ul>
        {writable && (
          <div className="form-actions">
            <Button variant="secondary" disabled={!canSave}>
              {t("saveDraft")}
            </Button>
            <Button
              type="button"
              disabled={!canPublish}
              onClick={() => setConfirmVersion(draft?.version ?? exam.version)}
            >
              {t("publish")}
            </Button>
            {importRoster.length > 0 && (
              <Suspense fallback={null}>
                <ExamGradeImportPanel
                  actor={actor}
                  run={run}
                  version={exam.version}
                  roster={importRoster}
                  disabled={busy || conflict || Boolean(draft)}
                />
              </Suspense>
            )}
          </div>
        )}
      </form>
      {writable && !conflict && (invalidScores || !hasCompleteGrades) && (
        <p>{t(invalidScores ? "invalidGrade" : "publishIncomplete")}</p>
      )}
      {((save.isError && !conflict) || review.isError || download.isError) && (
        <Notice kind="error">{t("failed")}</Notice>
      )}
      {save.isSuccess && <Notice>{t("saved")}</Notice>}
      <Dialog
        open={confirmVersion !== undefined}
        onOpenChange={(open) => {
          if (!open && !busy) setConfirmVersion(undefined);
        }}
        title={t("publish")}
        description={t("publishHint")}
      >
        <Button
          disabled={!canPublish}
          onClick={() => {
            if (confirmVersion !== undefined)
              save.mutate({ publish: true, version: confirmVersion });
          }}
        >
          {t("publish")}
        </Button>
        {conflict && conflictNotice}
        {((save.isError && !conflict) || review.isError) && (
          <Notice kind="error">{t("failed")}</Notice>
        )}
      </Dialog>
      {profile && (
        <Dialog
          open
          onOpenChange={(open) => {
            if (!open) setProfile(undefined);
          }}
          title={t("learnerProfile", { name: profile.name })}
          description={t("scoped")}
        >
          <PublishedExamResults actor={actor} participant={profile.id} />
        </Dialog>
      )}
    </section>
  );
}

export function PublishedExamResults({
  actor,
  participant,
  organisation,
  run,
}: {
  actor: string;
  participant?: string;
  organisation?: string;
  run?: string;
}) {
  const { t, i18n } = useTranslation("timedExam");
  const online = useOnline();
  const result = useQuery({
    ...publishedExamResultsQuery(actor, participant, organisation, run),
    enabled: online,
  });
  const rows =
    result.data?.results.filter((row) => !run || row.run_id === run) ?? [];
  const percent = (value: number) =>
    new Intl.NumberFormat(i18n.language, {
      style: "percent",
      maximumFractionDigits: 2,
    }).format(value / 100);
  if (!online || result.isPending) return null;
  return (
    <section className="panel learning-panel">
      <h3>{t(run ? "pdfResults" : "results")}</h3>
      {result.isError ? (
        <Notice kind="error">{t("failed")}</Notice>
      ) : !rows.length ? (
        <p>{t("empty")}</p>
      ) : (
        <>
          {!run && result.data && result.data.average !== null && (
            <p>
              <strong>
                {t("average", { score: percent(result.data.average) })}
              </strong>
            </p>
          )}
          <ul className="learning-resources">
            {rows.map((row) => (
              <li key={row.run_id}>
                <strong>
                  {row.course} · {row.title}
                </strong>
                <span>
                  {percent(row.score)} ·{" "}
                  {t(row.passed ? "passed" : "notPassed")}
                </span>
              </li>
            ))}
          </ul>
        </>
      )}
    </section>
  );
}
