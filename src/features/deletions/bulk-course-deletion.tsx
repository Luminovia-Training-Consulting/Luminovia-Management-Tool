/** One review for selected courses, using the existing per-course deletion and recovery protocol. */
import { useId, useEffect, useRef, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { SessionScroll } from "../../components/session-scroll";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { Field, Notice } from "../../components/common";
import { useOnline } from "../../lib/online";
import { useAuth } from "../auth/auth-context";
import {
  deletionAccessQuery,
  fetchDeletionPreview,
  fetchCoursePreviews,
  type DeletionPreview,
} from "./api";
import { executeBulkCourseDeletion } from "./bulk-course-deletion-api";
import { DeletionImpactList } from "./deletions";
import "./i18n";

type Course = { id: string; title: string; organisation_name: string };
type CourseReview = { course: Course; plan: DeletionPreview | null };

async function reviewCourses(
  courses: readonly Course[],
  signal: AbortSignal,
  report: (checked: number) => void,
) {
  const reviews = new Array<CourseReview>(courses.length);
  let next = 0;
  let checked = 0;
  function advance(count: number) {
    signal.throwIfAborted();
    checked += count;
    report(checked);
  }
  // Large selections use at most four concurrent requests of up to ten plans.
  // Fall back to the same individual reviews during rolling server upgrades.
  const size = courses.length > 10 ? 10 : 1;
  async function reviewNext() {
    while (next < courses.length) {
      signal.throwIfAborted();
      const start = next;
      next += size;
      const batch = courses.slice(start, next);
      if (batch.length > 1) {
        try {
          const plans = await fetchCoursePreviews(
            batch.map((course) => course.id),
            signal,
          );
          batch.forEach((course, i) => {
            reviews[start + i] = { course, plan: plans[i] };
          });
          advance(batch.length);
          continue;
        } catch {
          signal.throwIfAborted();
        }
      }
      for (const [i, course] of batch.entries()) {
        try {
          const plan = await fetchDeletionPreview(
            "course_run",
            course.id,
            signal,
          );
          reviews[start + i] = { course, plan };
        } catch {
          signal.throwIfAborted();
          reviews[start + i] = { course, plan: null };
        }
        advance(1);
      }
    }
  }
  await Promise.all(
    Array.from({ length: Math.min(4, courses.length) }, reviewNext),
  );
  return reviews;
}

/** Offers permanent deletion only when the active account can delete course runs. */
export function BulkCourseDeleteAction({
  selection,
  triggerLabel,
  onCompleted,
}: {
  selection: readonly Course[];
  triggerLabel?: string;
  onCompleted: (ids: readonly string[]) => void;
}) {
  const { t } = useTranslation("deletions");
  const { session } = useAuth();
  const actor = session!.user.id;
  const online = useOnline();
  const access = useQuery(deletionAccessQuery(actor));
  const [review, setReview] = useState<{ actor: string; courses: Course[] }>();
  if (!access.isSuccess || !access.data.kinds.includes("course_run"))
    return null;

  return (
    <>
      <Button
        type="button"
        variant="danger"
        hidden={!!review}
        disabled={!online || !selection.length || !!review}
        onClick={() => setReview({ actor, courses: [...selection] })}
      >
        {triggerLabel ?? t("bulkCourseReview")}
      </Button>
      {review?.actor === actor && (
        <BulkCourseDeletionDialog
          key={actor}
          actor={actor}
          selection={selection}
          courses={review.courses}
          close={(completed) => {
            setReview(undefined);
            if (completed.length) onCompleted(completed);
          }}
        />
      )}
    </>
  );
}

/** Reviews one stable selection before allowing any irreversible request. */
function BulkCourseDeletionDialog({
  actor,
  selection,
  courses,
  close,
}: {
  actor: string;
  selection: readonly Course[];
  courses: readonly Course[];
  close: (completed: readonly string[]) => void;
}) {
  const { t } = useTranslation("deletions");
  const { t: common } = useTranslation();
  const online = useOnline();
  const client = useQueryClient();
  const { session } = useAuth();
  const largeBatch = courses.length > 10;
  const [minimized, setMinimized] = useState(largeBatch);
  const [checked, setChecked] = useState(0);
  const [progress, setProgress] = useState(0);
  const fieldId = useId();
  const [currentCourses, setCurrentCourses] = useState(courses);
  const [text, setText] = useState("");
  const [acknowledged, setAcknowledged] = useState(false);
  const [expired, setExpired] = useState(false);
  const running = useRef<AbortController | null>(null);
  const focusFirstCourse = useRef(false);
  const firstCourse = useRef<HTMLElement>(null);
  useEffect(() => () => running.current?.abort(), []);
  const review = useQuery({
    queryKey: [
      "deletions",
      "bulk-course-preview",
      actor,
      currentCourses.map(({ id }) => id),
    ],
    queryFn: ({ signal }) => reviewCourses(currentCourses, signal, setChecked),
    enabled: online,
    retry: false,
    gcTime: 0,
    refetchOnMount: "always",
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  });
  useEffect(() => {
    if (!focusFirstCourse.current || review.isFetching || !review.data) return;
    focusFirstCourse.current = false;
    firstCourse.current?.focus();
  }, [review.data, review.isFetching]);
  const plans =
    review.data?.flatMap(({ plan }) =>
      plan?.can_confirm && !plan.blockers.length ? [plan] : [],
    ) ?? [];
  const save = useMutation({
    mutationFn: async (reviewedPlans: readonly DeletionPreview[]) => {
      const controller = new AbortController();
      running.current = controller;
      setProgress(0);
      try {
        return await executeBulkCourseDeletion(
          client,
          actor,
          reviewedPlans,
          controller.signal,
          setProgress,
          session ?? undefined,
        );
      } finally {
        running.current = null;
      }
    },
  });
  const stopped = save.data?.stopped;
  const completed = save.data?.completed ?? [];
  const blocked = plans.length !== currentCourses.length;
  const resetConfirmation = () => {
    setText("");
    setAcknowledged(false);
    setExpired(false);
    setChecked(0);
    save.reset();
  };
  const refreshReview = () => {
    resetConfirmation();
    void review.refetch();
  };
  const reviewEligible = () => {
    const eligible = new Set(plans.map(({ id }) => id));
    resetConfirmation();
    focusFirstCourse.current = true;
    setCurrentCourses(currentCourses.filter(({ id }) => eligible.has(id)));
  };

  const selectedIds = new Set(selection.map(({ id }) => id));
  if (save.isIdle && courses.some(({ id }) => !selectedIds.has(id))) {
    return (
      <Button type="button" variant="secondary" onClick={() => close([])}>
        {t("bulkChanged")}
      </Button>
    );
  }
  const status = save.isPending
    ? t("bulkCourseRunning", { done: progress, total: plans.length })
    : save.data
      ? t("bulkResult", {
          done: completed.length,
          total: currentCourses.length,
        })
      : review.isFetching
        ? largeBatch
          ? t("bulkChecking", { done: checked, total: currentCourses.length })
          : t("previewLoading")
        : t("bulkOpenReview", { total: currentCourses.length });
  if (minimized)
    return (
      <div className="bulk-deletion-progress">
        <Button
          type="button"
          variant="secondary"
          onClick={() => setMinimized(false)}
        >
          <span role="status">{status}</span>
        </Button>
        {(review.isFetching || save.isPending) && (
          <progress
            aria-label={status}
            value={save.isPending ? progress : checked}
            max={currentCourses.length}
          />
        )}
        {save.isPending && <small>{t("bulkStay")}</small>}
        {save.isIdle && (
          <Button type="button" variant="ghost" onClick={() => close([])}>
            {common("cancel")}
          </Button>
        )}
      </div>
    );
  const minimize = (
    <Button
      type="button"
      variant="secondary"
      onClick={() => setMinimized(true)}
    >
      {t("bulkMinimize")}
    </Button>
  );
  return (
    <Dialog
      wide
      open
      title={t("bulkCourseTitle")}
      description={t("irreversible")}
      closeDisabled={save.isPending}
      onOpenChange={(open) => {
        if (!open && !save.isPending) close(completed);
      }}
    >
      <div className="permanent-deletion-dialog">
        {save.data ? (
          <>
            {completed.length > 0 && (
              <Notice kind="success">
                {t("bulkCourseCompleted", { count: completed.length })}
              </Notice>
            )}
            {stopped && (
              <Notice kind="error">
                <p>
                  {t("bulkCourseStopped", {
                    name:
                      currentCourses.find(({ id }) => id === stopped.id)
                        ?.title ?? t("course_run"),
                  })}
                </p>
                <p>{t("bulkCourseResume")}</p>
              </Notice>
            )}
            <Button
              type="button"
              variant="secondary"
              onClick={() => close(completed)}
            >
              {common("close")}
            </Button>
          </>
        ) : save.isPending ? (
          <>
            <p role="status">{status}</p>
            <progress value={progress} max={plans.length} aria-label={status} />
            <small>{t("bulkStay")}</small>
            {minimize}
          </>
        ) : !online ? (
          <Notice>{common("offline")}</Notice>
        ) : review.isPending || review.isFetching ? (
          <>
            <p role="status">{status}</p>
            {minimize}
          </>
        ) : (
          <>
            {review.data && (
              <SessionScroll label={t("impact")}>
                <ul className="deletion-bulk-courses">
                  {review.data.map(({ course, plan }, index) => (
                    <li key={course.id}>
                      <strong
                        ref={index === 0 ? firstCourse : null}
                        tabIndex={index === 0 ? -1 : undefined}
                      >
                        {course.title}
                      </strong>
                      <small className="muted">
                        {course.organisation_name}
                      </small>
                      {plan ? (
                        <DeletionImpactList
                          plan={plan}
                          close={() => close([])}
                        />
                      ) : (
                        <p className="deletion-bulk-blocker">
                          {t("bulkCourseReviewFailed")}
                        </p>
                      )}
                    </li>
                  ))}
                </ul>
              </SessionScroll>
            )}
            {blocked || expired || save.isError ? (
              <>
                <Notice kind="error">
                  {t(expired ? "expires" : "bulkCourseBlocked")}
                </Notice>
                <Button
                  type="button"
                  variant="secondary"
                  onClick={refreshReview}
                >
                  {common("retry")}
                </Button>
                {blocked && plans.length > 0 && (
                  <Button
                    type="button"
                    variant="secondary"
                    onClick={reviewEligible}
                  >
                    {t("bulkCourseReviewEligible", { count: plans.length })}
                  </Button>
                )}
              </>
            ) : (
              <>
                <label className="deletion-ack">
                  <input
                    type="checkbox"
                    checked={acknowledged}
                    disabled={save.isPending}
                    onChange={(event) =>
                      setAcknowledged(event.currentTarget.checked)
                    }
                  />
                  {t("bulkCourseAcknowledge")}
                </label>
                <Field id={fieldId} label={t("typeDelete")}>
                  <input
                    id={fieldId}
                    autoComplete="off"
                    value={text}
                    disabled={save.isPending}
                    onChange={(event) => setText(event.currentTarget.value)}
                  />
                </Field>
                <Button
                  type="button"
                  variant="danger"
                  disabled={
                    !acknowledged || text !== "DELETE" || save.isPending
                  }
                  onClick={() => {
                    if (
                      plans.some(
                        (plan) => Date.parse(plan.expires_at) <= Date.now(),
                      )
                    ) {
                      setExpired(true);
                      return;
                    }
                    if (largeBatch) setMinimized(true);
                    save.mutate(plans);
                  }}
                >
                  {t("bulkCourseTitle")}
                </Button>
              </>
            )}
          </>
        )}
      </div>
    </Dialog>
  );
}
