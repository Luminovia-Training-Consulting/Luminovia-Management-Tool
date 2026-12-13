/** A course-scoped native exam with versioned papers, private answers and explicit grade release. */
import { refreshExamPreparation } from "./exam-preparation-cache";
import { weightedGradebookKey } from "./weighted-gradebook-api";
import {
  lazy,
  Suspense,
  useEffect,
  useId,
  useState,
  type Dispatch,
  type SetStateAction,
} from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { DateTime } from "luxon";
import { useTranslation } from "react-i18next";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { dateTime, resolveScheduleWindow } from "../../lib/dates";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { requireOnline, useOnline } from "../../lib/online";
import { db } from "../../lib/supabase";
import { downloadCsv } from "../../lib/csv";
import {
  textExamCommand,
  textExamDraft,
  textExamExportPage,
  textExamExportRequest,
  textExamState,
  type TextExamCommand,
  type TextExamState,
} from "./course-text-exam-schema";
import { ExamTimeRemaining } from "./exam-time-remaining";
import { CourseExamCard } from "./course-exam-card";
import "./course-text-exam-i18n";

type Props = {
  actor: string;
  course: string;
  zone: string;
  mode?: "full" | "setup" | "review";
  active?: boolean;
  initialRevision?: number;
};
type Paper = NonNullable<TextExamState["exam"]>;
type Attempt = NonNullable<TextExamState["attempt"]>;
type Review = NonNullable<TextExamState["review"]>;
type WithoutRun<T> = T extends unknown ? Omit<T, "p_run_id"> : never;
type Action = WithoutRun<TextExamCommand>;
type Run = (command: Action) => Promise<unknown>;
type LearnerAnswerDraft = {
  paper: number;
  revision: number;
  answers: string[];
};
/** Local marks stay bound to the exact candidate, sitting, and reviewed revision. */
type StaffReviewDraft = {
  paper: number;
  learner: string;
  revision: number;
  releasedAt: string | null;
  points: string[];
  feedback: string;
};

const TextExamGradeImport = lazy(() =>
  import("./text-exam-grade-import-panel").then((module) => ({
    default: module.TextExamGradeImport,
  })),
);

/** Use the current actor's projection for the disclosure and any chosen revision. */
const textExamKey = (actor: string, course: string) =>
  ["course-text-exam", actor, course] as const;
function textExamRead(
  actor: string,
  course: string,
  revision: number | null = null,
  learner: string | null = null,
  offset = 0,
) {
  return {
    queryKey: [...textExamKey(actor, course), revision, learner, offset],
    retry: false as const,
    queryFn: async ({ signal }: { signal: AbortSignal }) => {
      const { data, error } = await db()
        .rpc("course_text_exam", {
          p_run_id: course,
          p_revision: revision,
          p_learner_id: learner,
          p_offset: offset,
        })
        .abortSignal(signal);
      if (error) throw error;
      return textExamState.parse(data);
    },
  };
}

/** Load the actor's current exam only after opening the course exam card. */
export function CourseTextExam({
  description,
  initiallyOpen = false,
  ...props
}: Props & { description?: string; initiallyOpen?: boolean }) {
  const { t } = useTranslation("textExam");
  const [visited, setVisited] = useState(initiallyOpen);
  const workspace = (
    <ExamWorkspace key={props.actor + ":" + props.course} {...props} />
  );
  if (description)
    return (
      <CourseExamCard
        title={t("title")}
        description={description}
        initiallyOpen={initiallyOpen}
      >
        {workspace}
      </CourseExamCard>
    );

  return (
    <details
      className="panel learning-panel space-y-3"
      open={initiallyOpen || undefined}
      onToggle={(event) => {
        if (event.currentTarget.open) setVisited(true);
      }}
    >
      <summary>{t("title")}</summary>
      {visited && workspace}
    </details>
  );
}

function ExamWorkspace({
  actor,
  course,
  zone,
  mode = "full",
  active = true,
  initialRevision,
}: Props) {
  const { t, i18n } = useTranslation("textExam");
  const id = useId();
  const online = useOnline();
  const client = useQueryClient();
  const [revision, setRevision] = useState(initialRevision);
  const [learner, setLearner] = useState("");
  const [offset, setOffset] = useState(0);
  const [answerDraft, setAnswerDraft] = useState<LearnerAnswerDraft>();
  const [reviewDraft, setReviewDraft] = useState<StaffReviewDraft>();
  const [reviewNavigation, setReviewNavigation] = useState<() => void>();
  const hasReviewDraft = reviewDraft !== undefined;
  useEffect(() => {
    if (!hasReviewDraft) return;
    const warn = (event: BeforeUnloadEvent) => event.preventDefault();
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [hasReviewDraft]);
  const key = textExamKey(actor, course);
  const read = useQuery({
    ...textExamRead(actor, course, revision, learner || null, offset),
    // Opening results must recheck the release even if setup read the same
    // actor's data moments ago. Inactive sections can retain their local drafts.
    enabled: online && active,
    ...(mode === "review" && { staleTime: 0 }),
    refetchInterval: (query) => {
      const data = query.state.data;
      if (!data?.exam) return false;
      if (!data.exam.questions) return 10_000;
      if (data.staff && data.can_write && data.exam.published_at) {
        const untilGrading =
          Date.parse(data.exam.deadline) - Date.parse(data.now);
        if (untilGrading > 0)
          return Math.min(10_000, Math.max(1000, untilGrading));
      }
      return false;
    },
  });
  // A new work-in-progress version must not hide the latest published paper
  // from the correction view.
  if (
    mode === "review" &&
    revision === undefined &&
    read.data?.staff &&
    !read.data.exam?.published_at
  ) {
    const published = read.data.versions.find((item) => item.published_at);
    if (published) setRevision(published.revision);
  }
  const write = useMutation({
    mutationFn: async (action: Action) => {
      requireOnline();
      const { data, error } = await db().rpc(
        "course_text_exam_action",
        textExamCommand.parse({ p_run_id: course, ...action }),
      );
      if (error) throw error;
      if (!Number.isInteger(data))
        throw new Error("Unconfirmed text exam action");
      return data;
    },
    onSuccess: async (_revision, action) => {
      await Promise.all([
        client.invalidateQueries({ queryKey: key }),
        (action.p_action === "save_exam" || action.p_action === "publish") &&
          refreshExamPreparation(client, actor, course),
        action.p_action === "release" &&
          client.invalidateQueries({
            queryKey: weightedGradebookKey(actor, course),
          }),
      ]);
      if (action.p_action === "save_review") {
        setReviewDraft((draft) =>
          draft?.paper === action.p_revision &&
          draft.learner === action.p_payload.learner_id &&
          draft.revision === action.p_expected
            ? undefined
            : draft,
        );
      }
    },
  });
  const grades = useMutation({
    mutationFn: async (paperRevision: number) => {
      requireOnline();
      const rows: unknown[][] = [
        [
          "learner_id",
          "learner",
          "exam_revision",
          "grade_revision",
          "submitted_at",
          "score",
          "max_points",
          "passed",
          "released_at",
        ],
      ];
      let after: string | null = null;
      let asOf: string | null = null;
      do {
        const { data, error } = await db().rpc(
          "course_text_exam_grade_export",
          textExamExportRequest.parse({
            p_run_id: course,
            p_revision: paperRevision,
            p_after: after,
            p_as_of: asOf,
          }),
        );
        if (error) throw error;
        const page = textExamExportPage.parse(data);
        if (
          (after && page.next && page.next <= after) ||
          (asOf && asOf !== page.as_of)
        )
          throw new Error("Exam export pagination changed");
        for (const row of page.rows)
          rows.push([
            row.learner_id,
            row.name,
            paperRevision,
            row.grade_revision,
            row.submitted_at,
            row.score,
            row.max_points,
            row.passed,
            row.released_at,
          ]);
        after = page.next;
        asOf = page.as_of;
      } while (after);
      const { data, error } = await db().auth.getSession();
      if (error || data.session?.user.id !== actor)
        throw new Error("Exam export actor changed");
      downloadCsv(`text-exam-grades-v${paperRevision}.csv`, rows);
    },
  });
  const reload = () => {
    write.reset();
    void read.refetch();
  };
  // Keep the local edit above the request fallback. A failed read can hide the
  // paper safely without dropping answers before the learner retries the read.
  const readDenied = isDatabasePermissionDenied(read.error);
  if (
    answerDraft &&
    (readDenied ||
      (read.isSuccess &&
        (read.data.staff ||
          !read.data.exam?.questions ||
          read.data.exam.revision !== answerDraft.paper ||
          read.data.attempt?.submitted_at ||
          answerDraft.answers.every(
            (answer, index) =>
              answer === (read.data.attempt?.answers[index] ?? ""),
          ))))
  )
    setAnswerDraft(undefined);
  if (
    reviewDraft &&
    (readDenied ||
      (read.isSuccess &&
        (!read.data.staff ||
          !read.data.attempt?.submitted_at ||
          !read.data.exam?.questions ||
          read.data.exam.revision !== reviewDraft.paper ||
          learner !== reviewDraft.learner)))
  ) {
    setReviewDraft(undefined);
    setReviewNavigation(undefined);
  }
  if (read.isPending)
    return online ? <Loading /> : <p role="status">{t("offline")}</p>;
  if (read.isError) {
    return online ? (
      <ErrorState retry={reload} />
    ) : (
      <p role="status">{t("offline")}</p>
    );
  }

  const state = read.data;
  const setup = mode !== "review";
  const review = mode !== "setup";
  const paper =
    mode === "review" && !state.exam?.published_at ? null : state.exam;
  const versions =
    mode === "review"
      ? state.versions.filter((item) => item.published_at)
      : state.versions;
  const showVersions =
    versions.length > 1 ||
    (setup && state.can_author && revision !== undefined);
  const day = (iso: string) => dateTime(iso, i18n.language, zone);
  const pending = write.isPending;
  const disabled = pending || !state.can_write || !online;
  const conflict =
    typeof write.error === "object" &&
    write.error !== null &&
    "code" in write.error &&
    write.error.code === "PT409";
  function navigateReview(change: () => void) {
    if (pending) return;
    const navigate = () => {
      write.reset();
      change();
    };
    if (reviewDraft) setReviewNavigation(() => navigate);
    else navigate();
  }

  return (
    <div className="space-y-4" aria-busy={pending}>
      {!online && <p role="status">{t("offline")}</p>}
      {online && !state.can_write && <p role="status">{t("readOnly")}</p>}
      {showVersions && (
        <Field id={id + "-version"} label={t("versionChoice")}>
          <select
            value={revision ?? ""}
            disabled={pending}
            onChange={(event) => {
              const next = event.target.value
                ? Number(event.target.value)
                : undefined;
              navigateReview(() => {
                setRevision(next);
                setOffset(0);
                setLearner("");
              });
            }}
          >
            {(mode !== "review" || state.exam?.published_at) && (
              <option value="">{t("current")}</option>
            )}
            {versions.map((version) => (
              <option value={version.revision} key={version.revision}>
                {t("versionLabel", {
                  title: version.title,
                  number: version.revision,
                })}
                {!version.published_at && " · " + t("draftVersion")}
              </option>
            ))}
          </select>
        </Field>
      )}
      {paper && (
        <div>
          <h3 className="text-lg font-semibold">{paper.title}</h3>
          <p>
            {t("start")}: {day(paper.opens_at)}
          </p>
          <p>
            {t("deadline")}: {day(paper.deadline)}
          </p>
          {state.staff && (
            <p>{t(paper.published_at ? "publishedVersion" : "draftVersion")}</p>
          )}
        </div>
      )}
      {review && state.staff && paper?.published_at && (
        <div className="space-y-2">
          <div className="form-actions">
            <Button
              type="button"
              variant="secondary"
              disabled={!online || grades.isPending}
              onClick={() => grades.mutate(paper.revision)}
            >
              {t(grades.isPending ? "exporting" : "exportGrades")}
            </Button>
            {paper.questions &&
              state.submissions.length > 0 &&
              Date.parse(state.now) >= Date.parse(paper.deadline) && (
                <Suspense fallback={null}>
                  <TextExamGradeImport
                    course={course}
                    version={paper.revision}
                    offset={offset}
                    maxima={paper.questions.map(
                      (question) => question.max_points,
                    )}
                    submissions={state.submissions}
                    disabled={disabled || hasReviewDraft}
                    refresh={() => client.invalidateQueries({ queryKey: key })}
                  />
                </Suspense>
              )}
          </div>
          {grades.isError && <Notice kind="error">{t("exportFailed")}</Notice>}
        </div>
      )}
      {setup && state.time_allowances && paper && (
        <ExamTimeAllowances
          key={paper.revision}
          allowances={state.time_allowances}
          revision={paper.revision}
          offset={offset}
          page={setOffset}
          disabled={disabled}
          run={write.mutateAsync}
        />
      )}
      {!paper && (!setup || !state.can_author) && <p>{t("noExam")}</p>}
      {setup &&
        state.can_author &&
        state.head_revision !== null &&
        revision === undefined && (
          <ExamAuthor
            key={state.head_revision + ":" + paper?.published_at}
            paper={paper}
            zone={zone}
            expected={state.head_revision}
            disabled={disabled}
            run={write.mutateAsync}
          />
        )}
      {state.staff &&
        paper?.questions &&
        (!state.can_author || revision !== undefined || paper.published_at) && (
          <details className="space-y-2">
            <summary>{t("questions")}</summary>
            <ol className="list-decimal space-y-2 pl-5">
              {paper.questions.map((question, index) => (
                <li key={index}>
                  <p className="preserve-text">{question.prompt}</p>
                  <p>{t("max", { points: question.max_points })}</p>
                </li>
              ))}
            </ol>
          </details>
        )}
      {review &&
        paper?.published_at &&
        (state.staff ? (
          <StaffMarking
            state={state}
            paper={paper}
            learner={learner}
            offset={offset}
            setLearner={(next) =>
              navigateReview(() => {
                setRevision(paper.revision);
                setLearner(next);
              })
            }
            page={(next) =>
              navigateReview(() => {
                setRevision(paper.revision);
                setOffset(next);
                setLearner("");
              })
            }
            disabled={disabled || conflict}
            navigationDisabled={pending || !online}
            draft={reviewDraft}
            setDraft={setReviewDraft}
            run={write.mutateAsync}
            loadedAt={read.dataUpdatedAt}
            day={day}
          />
        ) : mode === "review" ? (
          state.review ? (
            <ReleasedReview review={state.review} />
          ) : (
            <p>
              {t(state.attempt?.submitted_at ? "awaitingGrade" : "noGradeYet")}
            </p>
          )
        ) : (
          <LearnerPaper
            key={paper.revision}
            state={state}
            paper={paper}
            draft={answerDraft}
            setDraft={setAnswerDraft}
            disabled={disabled}
            run={write.mutateAsync}
            loadedAt={read.dataUpdatedAt}
            day={day}
          />
        ))}
      {write.isSuccess && <Notice>{t("saved")}</Notice>}
      {write.isError && (
        <Notice kind="error">
          <p>{t(conflict ? "conflict" : "saveError")}</p>
          {conflict && (
            <Button variant="secondary" onClick={reload}>
              {t("reload")}
            </Button>
          )}
        </Notice>
      )}
      <Dialog
        open={reviewNavigation !== undefined}
        onOpenChange={(open) => {
          if (!open) setReviewNavigation(undefined);
        }}
        title={t("discardReview")}
        description={t("discardReviewHint")}
      >
        <div className="flex flex-wrap justify-end gap-2">
          <Button
            type="button"
            variant="secondary"
            onClick={() => setReviewNavigation(undefined)}
          >
            {t("keepReview")}
          </Button>
          <Button
            type="button"
            onClick={() => {
              setReviewDraft(undefined);
              setReviewNavigation(undefined);
              reviewNavigation?.();
            }}
          >
            {t("discardReview")}
          </Button>
        </div>
      </Dialog>
    </div>
  );
}

function ExamTimeAllowances({
  allowances,
  revision,
  offset,
  page,
  disabled,
  run,
}: {
  allowances: NonNullable<TextExamState["time_allowances"]>;
  revision: number;
  offset: number;
  page: (offset: number) => void;
  disabled: boolean;
  run: Run;
}) {
  const { t } = useTranslation("textExam");
  const id = useId();
  const [learner, setLearner] = useState("");
  const selected = allowances.rows.find((row) => row.learner_id === learner);
  if (allowances.rows.length === 0 && offset === 0) return null;

  return (
    <details className="space-y-2">
      <summary>{t("extraTime")}</summary>
      <p>{t("extraTimeHint")}</p>
      <Field id={id + "-learner"} label={t("extraTimeCandidate")}>
        <select
          disabled={disabled}
          value={selected?.learner_id ?? ""}
          onChange={(event) => setLearner(event.target.value)}
        >
          <option value="">{t("extraTimeSelect")}</option>
          {allowances.rows.map((row) => (
            <option value={row.learner_id} key={row.learner_id}>
              {row.name ?? t("candidate")}
            </option>
          ))}
        </select>
      </Field>
      {selected && (
        <ExtraTimeForm
          key={selected.learner_id + ":" + selected.revision}
          selected={selected}
          revision={revision}
          disabled={disabled}
          run={run}
        />
      )}
      {(offset > 0 || allowances.has_more) && (
        <div className="form-actions">
          <Button
            variant="secondary"
            disabled={disabled || offset === 0}
            onClick={() => {
              setLearner("");
              page(Math.max(0, offset - 25));
            }}
          >
            {t("previous")}
          </Button>
          <Button
            variant="secondary"
            disabled={disabled || !allowances.has_more}
            onClick={() => {
              setLearner("");
              page(offset + 25);
            }}
          >
            {t("next")}
          </Button>
        </div>
      )}
    </details>
  );
}

function ExtraTimeForm({
  selected,
  revision,
  disabled,
  run,
}: {
  selected: NonNullable<TextExamState["time_allowances"]>["rows"][number];
  revision: number;
  disabled: boolean;
  run: Run;
}) {
  const { t } = useTranslation("textExam");
  const id = useId();
  const [minutes, setMinutes] = useState(String(selected.extra_minutes));
  const extraMinutes = Number(minutes);
  const valid =
    minutes !== "" &&
    Number.isInteger(extraMinutes) &&
    extraMinutes >= 0 &&
    extraMinutes <= 480;

  return (
    <form
      className="space-y-2"
      onSubmit={(event) => {
        event.preventDefault();
        if (!valid || disabled) return;
        void run({
          p_action: "set_extra_time",
          p_revision: revision,
          p_expected: selected.revision,
          p_payload: {
            learner_id: selected.learner_id,
            extra_minutes: extraMinutes,
          },
        }).catch(() => undefined);
      }}
    >
      <Field id={id} label={t("extraMinutes")}>
        <input
          type="number"
          min={0}
          max={480}
          step={1}
          value={minutes}
          disabled={disabled}
          onChange={(event) => setMinutes(event.target.value)}
        />
      </Field>
      <Button type="submit" disabled={disabled || !valid}>
        {t("saveExtraTime")}
      </Button>
    </form>
  );
}

function ExamAuthor({
  paper,
  expected,
  zone,
  disabled,
  run,
}: {
  paper: Paper | null;
  expected: number;
  zone: string;
  disabled: boolean;
  run: Run;
}) {
  const { t } = useTranslation("textExam");
  const id = useId();
  const localTime = (date?: string) =>
    date ? DateTime.fromISO(date, { zone }).toFormat("yyyy-MM-dd'T'HH:mm") : "";
  const [title, setTitle] = useState(paper?.title ?? "");
  const [opens, setOpens] = useState(localTime(paper?.opens_at));
  const [closes, setCloses] = useState(localTime(paper?.closes_at));
  const [minimum, setMinimum] = useState(String(paper?.pass_percent ?? 70));
  const [secondReviewer, setSecondReviewer] = useState(
    paper?.second_reviewer_required ?? false,
  );
  const [nextQuestion, setNextQuestion] = useState(
    (paper?.questions?.length ?? 1) + 1,
  );
  const [questions, setQuestions] = useState(
    (paper?.questions ?? [{ prompt: "", max_points: 1 }]).map(
      (question, index) => ({
        id: index + 1,
        prompt: question.prompt,
        points: String(question.max_points),
      }),
    ),
  );
  const [invalid, setInvalid] = useState(false);
  const [dirty, setDirty] = useState(false);
  const canPublish = Boolean(paper && !paper.published_at && !dirty);
  return (
    <details
      className="space-y-3"
      open={paper?.published_at ? undefined : true}
    >
      <summary>{t("editor")}</summary>
      {paper?.published_at && <p>{t("draftAfterPublish")}</p>}
      <form
        className="space-y-3"
        onChange={() => {
          setInvalid(false);
          setDirty(true);
        }}
        onSubmit={(event) => {
          event.preventDefault();
          const window = resolveScheduleWindow(
            { starts_at: opens, ends_at: closes, time_zone: zone },
            paper
              ? {
                  starts_at: paper.opens_at,
                  ends_at: paper.closes_at,
                  time_zone: zone,
                }
              : undefined,
          );
          if (!window) return setInvalid(true);
          const result = textExamDraft.safeParse({
            title,
            opens_at: window.starts_at,
            closes_at: window.ends_at,
            pass_percent: Number(minimum),
            second_reviewer_required: secondReviewer,
            questions: questions.map((question) => ({
              prompt: question.prompt,
              max_points: Number(question.points),
            })),
          });
          if (!result.success) return setInvalid(true);
          void run({
            p_action: "save_exam",
            p_revision: null,
            p_expected: expected,
            p_payload: result.data,
          }).catch(() => undefined);
        }}
      >
        <fieldset className="space-y-3" disabled={disabled}>
          <Field id={id + "-name"} label={t("name")}>
            <input
              value={title}
              onChange={(event) => setTitle(event.target.value)}
              maxLength={160}
              required
            />
          </Field>
          <p>{t("zone", { zone })}</p>
          <div className="form-row">
            <Field id={id + "-open"} label={t("start")}>
              <input
                type="datetime-local"
                value={opens}
                onChange={(event) => setOpens(event.target.value)}
                required
              />
            </Field>
            <Field id={id + "-close"} label={t("end")}>
              <input
                type="datetime-local"
                value={closes}
                onChange={(event) => setCloses(event.target.value)}
                required
              />
            </Field>
            <Field id={id + "-pass"} label={t("threshold")}>
              <input
                type="number"
                min={1}
                max={100}
                value={minimum}
                onChange={(event) => setMinimum(event.target.value)}
                required
              />
            </Field>
          </div>
          <label className="checkbox-row">
            <input
              type="checkbox"
              checked={secondReviewer}
              onChange={(event) =>
                setSecondReviewer(event.currentTarget.checked)
              }
            />
            {t("secondReviewer")}
          </label>
          {questions.map((question, index) => (
            <fieldset
              className="space-y-2 rounded-md border p-3"
              key={question.id}
            >
              <legend>{t("number", { number: index + 1 })}</legend>
              <Field id={id + "-prompt-" + question.id} label={t("prompt")}>
                <textarea
                  rows={3}
                  maxLength={2000}
                  required
                  value={question.prompt}
                  onChange={(event) => {
                    const prompt = event.target.value;
                    setQuestions((items) =>
                      items.map((item) =>
                        item.id === question.id ? { ...item, prompt } : item,
                      ),
                    );
                  }}
                />
              </Field>
              <Field id={id + "-points-" + question.id} label={t("points")}>
                <input
                  type="number"
                  min={1}
                  max={999}
                  value={question.points}
                  required
                  onChange={(event) => {
                    const points = event.target.value;
                    setQuestions((items) =>
                      items.map((item) =>
                        item.id === question.id ? { ...item, points } : item,
                      ),
                    );
                  }}
                />
              </Field>
              {questions.length > 1 && (
                <Button
                  type="button"
                  variant="secondary"
                  onClick={() => {
                    setDirty(true);
                    setQuestions((items) =>
                      items.filter((item) => item.id !== question.id),
                    );
                  }}
                >
                  {t("remove", { number: index + 1 })}
                </Button>
              )}
            </fieldset>
          ))}
          <div className="flex flex-wrap gap-2">
            <Button
              type="button"
              variant="secondary"
              disabled={questions.length >= 20}
              onClick={() => {
                setDirty(true);
                setNextQuestion((next) => next + 1);
                setQuestions((items) => [
                  ...items,
                  { id: nextQuestion, prompt: "", points: "1" },
                ]);
              }}
            >
              {t("add")}
            </Button>
            <Button disabled={!dirty}>{t("saveDraft")}</Button>
          </div>
        </fieldset>
        {invalid && <Notice kind="error">{t("invalid")}</Notice>}
      </form>
      {canPublish && (
        <Confirm
          label={t("publish")}
          details={t("publishPrompt")}
          disabled={disabled}
          submit={() =>
            run({
              p_action: "publish",
              p_revision: null,
              p_expected: expected,
              p_payload: {},
            })
          }
        />
      )}
    </details>
  );
}

/** End editing on the server's clock, even if the local clock differs. */
function useExamClock(serverTime: string, loadedAt: number) {
  const [clock, setClock] = useState(() => Date.now());
  useEffect(() => {
    const interval = window.setInterval(() => setClock(Date.now()), 1000);
    return () => window.clearInterval(interval);
  }, []);
  return Date.parse(serverTime) + Math.max(0, clock - loadedAt);
}

function LearnerPaper({
  paper,
  state,
  draft,
  setDraft,
  disabled,
  run,
  loadedAt,
  day,
}: {
  paper: Paper;
  state: TextExamState;
  draft: LearnerAnswerDraft | undefined;
  setDraft: Dispatch<SetStateAction<LearnerAnswerDraft | undefined>>;
  disabled: boolean;
  run: Run;
  loadedAt: number;
  day: (date: string) => string;
}) {
  const { t } = useTranslation("textExam");
  const id = useId();
  const now = useExamClock(state.now, loadedAt);
  const attempt = state.attempt;
  const revision = attempt?.revision ?? 0;
  const submitted = attempt?.submitted_at;
  const closed = now >= Date.parse(paper.deadline);
  const saved = attempt?.answers ?? paper.questions?.map(() => "") ?? [];
  const dirty = !submitted && !closed && !!draft;
  const conflict = dirty && draft.revision !== revision;
  // Keep private answers in memory. The browser's normal reload warning
  // protects edits until PostgreSQL confirms a saved draft or submission.
  useEffect(() => {
    if (!dirty) return;
    const warn = (event: BeforeUnloadEvent) => event.preventDefault();
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [dirty]);

  if (!paper.questions) return <p>{t("notOpen")}</p>;

  const answers = draft?.answers ?? saved;
  const save = (command: "save_answers" | "submit") =>
    run({
      p_action: command,
      p_revision: paper.revision,
      p_expected: draft?.revision ?? revision,
      p_payload: { answers },
    }).then(() =>
      setDraft((current) => (current === draft ? undefined : current)),
    );
  return (
    <div className="space-y-3">
      <p role="status">
        {submitted
          ? t("submitted", { date: day(submitted) })
          : t(closed ? "closed" : "notSubmitted")}
      </p>
      {!submitted && !closed && (
        <ExamTimeRemaining deadline={paper.deadline} now={now} />
      )}
      {dirty && <p>{t("unsavedAnswers")}</p>}
      {conflict && (
        <Notice kind="error">
          <p>{t("answerConflict")}</p>
          <Button
            type="button"
            variant="secondary"
            onClick={() => setDraft(undefined)}
          >
            {t("useSavedAnswers")}
          </Button>
        </Notice>
      )}
      {paper.questions.map((question, index) => {
        const questionId = `${id}-question-${index}`;
        return (
          <fieldset className="space-y-2 rounded-md border p-3" key={index}>
            <legend>{t("number", { number: index + 1 })}</legend>
            <p className="preserve-text" id={questionId}>
              {question.prompt}
            </p>
            <p>{t("max", { points: question.max_points })}</p>
            <Field
              id={questionId + "-answer"}
              label={t("answer", { number: index + 1 })}
            >
              <textarea
                aria-describedby={questionId}
                rows={4}
                maxLength={4000}
                value={answers[index]}
                readOnly={Boolean(submitted) || closed || disabled}
                onChange={(event) => {
                  const updated = [...answers];
                  updated[index] = event.target.value;
                  setDraft({
                    paper: paper.revision,
                    answers: updated,
                    revision: draft?.revision ?? revision,
                  });
                }}
              />
            </Field>
          </fieldset>
        );
      })}
      {!submitted && !closed && (
        <div className="flex flex-wrap gap-2">
          <Button
            type="button"
            variant="secondary"
            disabled={disabled || conflict}
            onClick={() => void save("save_answers").catch(() => undefined)}
          >
            {t("saveDraft")}
          </Button>
          <Confirm
            label={t("submit")}
            details={t("submitPrompt")}
            disabled={
              disabled || conflict || answers.some((answer) => !answer.trim())
            }
            submit={() => save("submit")}
          />
        </div>
      )}
      {submitted &&
        (state.review ? (
          <ReleasedReview review={state.review} />
        ) : (
          <p>{t("awaitingGrade")}</p>
        ))}
    </div>
  );
}

function ReleasedReview({ review }: { review: Review }) {
  const { t } = useTranslation("textExam");
  return (
    <div className="space-y-2" role="status">
      <p className="font-semibold">
        {t(review.passed ? "passed" : "failed")} ·{" "}
        {t("result", { score: review.score, max: review.max_points })}
      </p>
      <ol className="list-decimal pl-5">
        {review.points.map((points, index) => (
          <li key={index}>
            {t("number", { number: index + 1 })}: {points}
          </li>
        ))}
      </ol>
      {review.feedback && <p className="preserve-text">{review.feedback}</p>}
    </div>
  );
}

function StaffMarking({
  state,
  paper,
  learner,
  offset,
  setLearner,
  page,
  disabled,
  navigationDisabled,
  draft,
  setDraft,
  run,
  loadedAt,
  day,
}: {
  state: TextExamState;
  paper: Paper;
  learner: string;
  offset: number;
  setLearner: (learner: string) => void;
  page: (offset: number) => void;
  disabled: boolean;
  navigationDisabled: boolean;
  draft: StaffReviewDraft | undefined;
  setDraft: (draft: StaffReviewDraft | undefined) => void;
  run: Run;
  loadedAt: number;
  day: (date: string) => string;
}) {
  const { t } = useTranslation("textExam");
  const id = useId();
  const now = useExamClock(state.now, loadedAt);
  const gradingOpen = now >= Date.parse(paper.deadline);
  const selectedIndex = state.submissions.findIndex(
    (candidate) => candidate.learner_id === learner,
  );
  const selected = state.submissions[selectedIndex];
  const nextUngraded =
    state.submissions
      .slice(selectedIndex + 1)
      .find((candidate) => candidate.review_state === "ungraded") ??
    state.submissions
      .slice(0, Math.max(0, selectedIndex))
      .find((candidate) => candidate.review_state === "ungraded");
  return (
    <section className="space-y-3" aria-labelledby={id + "-submissions"}>
      <h4 id={id + "-submissions"} className="font-semibold">
        {t("submissions")}
      </h4>
      {!gradingOpen && <p>{t("waitsForDeadline")}</p>}
      {state.submissions.length === 0 ? (
        <p>{t("noSubmission")}</p>
      ) : (
        <div className="flex flex-wrap items-end gap-2">
          <Field id={id + "-learner"} label={t("selectLearner")}>
            <select
              value={learner}
              disabled={!gradingOpen || navigationDisabled}
              onChange={(event) => setLearner(event.target.value)}
            >
              <option value="">{t("selectLearner")}</option>
              {state.submissions.map((candidate) => {
                const duplicate = state.submissions.some(
                  (other) =>
                    other.learner_id !== candidate.learner_id &&
                    other.name === candidate.name,
                );
                const suffix = duplicate
                  ? " · " + candidate.learner_id.slice(0, 8)
                  : "";
                return (
                  <option
                    value={candidate.learner_id}
                    key={candidate.learner_id}
                  >
                    {(candidate.name || t("candidate")) + suffix} ·{" "}
                    {t(candidate.review_state)}
                  </option>
                );
              })}
            </select>
          </Field>
          {nextUngraded && gradingOpen && (
            <Button
              type="button"
              variant="secondary"
              disabled={navigationDisabled}
              onClick={() => setLearner(nextUngraded.learner_id)}
            >
              {t("nextUngraded")}
            </Button>
          )}
        </div>
      )}
      {selected && (
        <p>
          {t("submitted", { date: day(selected.submitted_at) })} ·{" "}
          {t(selected.review_state)}
        </p>
      )}
      {(offset > 0 || state.has_more) && (
        <div className="flex flex-wrap gap-2">
          <Button
            variant="secondary"
            type="button"
            disabled={offset === 0 || navigationDisabled}
            onClick={() => page(offset - 25)}
          >
            {t("previous")}
          </Button>
          <Button
            variant="secondary"
            type="button"
            disabled={!state.has_more || navigationDisabled}
            onClick={() => page(offset + 25)}
          >
            {t("next")}
          </Button>
        </div>
      )}
      {learner && state.attempt && paper.questions && (
        <ReviewForm
          key={paper.revision + ":" + learner}
          questions={paper.questions}
          passPercent={paper.pass_percent}
          examRevision={paper.revision}
          attempt={state.attempt}
          review={state.review}
          learner={learner}
          draft={draft}
          setDraft={setDraft}
          disabled={disabled || !gradingOpen}
          run={run}
        />
      )}
    </section>
  );
}

function ReviewForm({
  questions,
  passPercent,
  examRevision,
  attempt,
  review,
  learner,
  draft,
  setDraft,
  disabled,
  run,
}: {
  questions: NonNullable<Paper["questions"]>;
  passPercent: number;
  examRevision: number;
  attempt: Attempt;
  review: Review | null;
  learner: string;
  draft: StaffReviewDraft | undefined;
  setDraft: (draft: StaffReviewDraft | undefined) => void;
  disabled: boolean;
  run: Run;
}) {
  const { t } = useTranslation("textExam");
  const id = useId();
  const revision = review?.revision ?? 0;
  const releasedAt = review?.released_at ?? null;
  const savedPoints = questions.map((_, index) =>
    String(review?.points[index] ?? ""),
  );
  const savedFeedback = review?.feedback ?? "";
  const points = draft?.points ?? savedPoints;
  const feedback = draft?.feedback ?? savedFeedback;
  const stale = Boolean(
    draft && (draft.revision !== revision || draft.releasedAt !== releasedAt),
  );
  const complete = points.every(
    (point, index) =>
      /^\d+$/.test(point) && Number(point) <= questions[index].max_points,
  );
  const score = points.reduce((total, point) => total + Number(point), 0);
  const max = questions.reduce(
    (total, question) => total + question.max_points,
    0,
  );
  const editable = !disabled && !stale;
  function update(values: string[], comment: string) {
    const matchesSaved =
      comment === savedFeedback &&
      values.every((point, index) => point === savedPoints[index]);
    setDraft(
      matchesSaved
        ? undefined
        : {
            paper: examRevision,
            learner,
            revision: draft?.revision ?? revision,
            releasedAt: draft ? draft.releasedAt : releasedAt,
            points: values,
            feedback: comment,
          },
    );
  }
  return (
    <div className="space-y-3">
      {review?.released_at && <ReleasedReview review={review} />}
      {stale ? (
        <Notice kind="error">
          <p>{t("reviewConflict")}</p>
          <Button
            type="button"
            variant="secondary"
            disabled={disabled}
            onClick={() => setDraft(undefined)}
          >
            {t("useSavedReview")}
          </Button>
        </Notice>
      ) : (
        draft && <p>{t("unsavedReview")}</p>
      )}
      <form
        className="space-y-3"
        onSubmit={(event) => {
          event.preventDefault();
          if (!editable || !draft || !complete) return;
          void run({
            p_action: "save_review",
            p_revision: examRevision,
            p_expected: draft.revision,
            p_payload: {
              learner_id: learner,
              points: points.map(Number),
              feedback,
            },
          }).catch(() => undefined);
        }}
      >
        <fieldset className="space-y-3">
          {questions.map((question, index) => (
            <fieldset className="space-y-2 rounded-md border p-3" key={index}>
              <legend>{t("number", { number: index + 1 })}</legend>
              <p className="preserve-text">{question.prompt}</p>
              <p>{t("max", { points: question.max_points })}</p>
              <div className="preserve-text rounded-md border p-3">
                {attempt.answers[index]}
              </div>
              <Field
                id={id + "-grade-" + index}
                label={t("awarded", { number: index + 1 })}
              >
                <input
                  type="number"
                  min={0}
                  max={question.max_points}
                  value={points[index]}
                  required
                  readOnly={!editable}
                  onChange={(event) => {
                    const updated = [...points];
                    updated[index] = event.target.value;
                    update(updated, feedback);
                  }}
                />
              </Field>
            </fieldset>
          ))}
          <Field id={id + "-feedback"} label={t("feedback")}>
            <textarea
              rows={4}
              maxLength={4000}
              value={feedback}
              readOnly={!editable}
              onChange={(event) => update(points, event.target.value)}
            />
          </Field>
          {complete && !stale && (draft || !review?.released_at) && (
            <p role="status">
              {t("result", { score, max })} ·{" "}
              {t(score * 100 >= max * passPercent ? "passed" : "failed")}
            </p>
          )}
          <Button disabled={!editable || !draft || !complete}>
            {t("saveReview")}
          </Button>
        </fieldset>
      </form>
      {review &&
        !review.released_at &&
        !draft &&
        review.can_release === false &&
        !disabled && <p role="status">{t("awaitingSecondReviewer")}</p>}
      {review && !review.released_at && !draft && (
        <Confirm
          key={review.revision}
          label={t("release")}
          details={t("releasePrompt")}
          disabled={disabled || review.can_release === false}
          submit={() =>
            run({
              p_action: "release",
              p_revision: examRevision,
              p_expected: review.revision,
              p_payload: { learner_id: learner },
            })
          }
        />
      )}
    </div>
  );
}

function Confirm({
  label,
  details,
  disabled,
  submit,
}: {
  label: string;
  details: string;
  disabled: boolean;
  submit: () => Promise<unknown>;
}) {
  const { t } = useTranslation("textExam");
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button type="button" disabled={disabled} onClick={() => setOpen(true)}>
        {label}
      </Button>
      <Dialog
        open={open}
        onOpenChange={setOpen}
        title={label}
        description={details}
      >
        <div className="flex flex-wrap justify-end gap-2">
          <Button
            type="button"
            variant="secondary"
            onClick={() => setOpen(false)}
          >
            {t("cancel")}
          </Button>
          <Button
            type="button"
            disabled={disabled}
            onClick={() => {
              setOpen(false);
              void submit().catch(() => undefined);
            }}
          >
            {label}
          </Button>
        </div>
      </Dialog>
    </>
  );
}
