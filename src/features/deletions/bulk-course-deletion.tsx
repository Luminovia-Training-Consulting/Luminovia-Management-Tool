/** One review for selected courses, using the existing per-course deletion and recovery protocol. */
import { useId, useEffect, useRef, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { SessionScroll } from "../../components/session-scroll";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { Field, Loading, Notice } from "../../components/common";
import { useOnline } from "../../lib/online";
import { useAuth } from "../auth/auth-context";
import {
  deletionAccessQuery,
  fetchDeletionPreview,
  type DeletionPreview,
} from "./api";
import { executeBulkCourseDeletion } from "./bulk-course-deletion-api";
import { DeletionImpactList } from "./deletions";
import "./i18n";

type Course = { id: string; title: string; organisation_name: string };
type CourseReview = { course: Course; plan: DeletionPreview | null };

async function reviewCourses(courses: readonly Course[], signal: AbortSignal) {
  const reviews: CourseReview[] = [];
  // Previewing creates short-lived server plans. Bound concurrent requests even
  // when the toolbar selection spans several pages of courses.
  for (let index = 0; index < courses.length; index += 4) {
    signal.throwIfAborted();
    const group = await Promise.all(
      courses
        .slice(index, index + 4)
        .map(async (course): Promise<CourseReview> => {
          try {
            return {
              course,
              plan: await fetchDeletionPreview("course_run", course.id, signal),
            };
          } catch {
            signal.throwIfAborted();
            return { course, plan: null };
          }
        }),
    );
    reviews.push(...group);
  }
  return reviews;
}

/** Offers permanent deletion only when the active account can delete course runs. */
export function BulkCourseDeleteAction({
  selection,
  onCompleted,
}: {
  selection: readonly Course[];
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
        disabled={!online || !selection.length}
        onClick={() => setReview({ actor, courses: [...selection] })}
      >
        {t("bulkCourseReview")}
      </Button>
      {review?.actor === actor && (
        <BulkCourseDeletionDialog
          key={actor}
          actor={actor}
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
  courses,
  close,
}: {
  actor: string;
  courses: readonly Course[];
  close: (completed: readonly string[]) => void;
}) {
  const { t } = useTranslation("deletions");
  const { t: common } = useTranslation();
  const online = useOnline();
  const client = useQueryClient();
  const fieldId = useId();
  const [text, setText] = useState("");
  const [acknowledged, setAcknowledged] = useState(false);
  const [expired, setExpired] = useState(false);
  const running = useRef<AbortController | null>(null);
  useEffect(() => () => running.current?.abort(), []);
  const review = useQuery({
    queryKey: [
      "deletions",
      "bulk-course-preview",
      actor,
      courses.map(({ id }) => id),
    ],
    queryFn: ({ signal }) => reviewCourses(courses, signal),
    enabled: online,
    retry: false,
    refetchOnMount: "always",
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  });
  const plans =
    review.data?.flatMap(({ plan }) =>
      plan?.can_confirm && !plan.blockers.length ? [plan] : [],
    ) ?? [];
  const save = useMutation({
    mutationFn: async (reviewedPlans: readonly DeletionPreview[]) => {
      const controller = new AbortController();
      running.current = controller;
      try {
        return await executeBulkCourseDeletion(
          client,
          actor,
          reviewedPlans,
          controller.signal,
        );
      } finally {
        running.current = null;
      }
    },
  });
  const stopped = save.data?.stopped;
  const completed = save.data?.completed ?? [];
  const blocked = plans.length !== courses.length;
  const refreshReview = () => {
    setText("");
    setAcknowledged(false);
    setExpired(false);
    save.reset();
    void review.refetch();
  };

  return (
    <Dialog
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
                      courses.find(({ id }) => id === stopped.id)?.title ??
                      t("course_run"),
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
          <p role="status">{t("bulkCourseRunning")}</p>
        ) : !online ? (
          <Notice>{common("offline")}</Notice>
        ) : review.isPending || review.isFetching ? (
          <Loading />
        ) : (
          <>
            {review.data && (
              <SessionScroll label={t("impact")}>
                <ul className="deletion-bulk-courses">
                  {review.data.map(({ course, plan }) => (
                    <li key={course.id}>
                      <strong>{course.title}</strong>
                      <small className="muted">
                        {course.organisation_name}
                      </small>
                      {plan ? (
                        <DeletionImpactList plan={plan} />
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
