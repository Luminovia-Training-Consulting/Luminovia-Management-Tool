import { useEffect, useId, useRef, useState, type FormEvent } from "react";
import {
  queryOptions,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link, useLocation } from "react-router-dom";
import { z } from "zod";
import { Button } from "../../components/ui/button";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { dateTime } from "../../lib/dates";
import { requireOnline, useOnline } from "../../lib/online";
import { db } from "../../lib/supabase";
import { courseStartInput, courseStartResponse } from "./course-start-schema";
import { isCourseStartCheck } from "./schema";
import "./i18n";

const labels = {
  ready: "startReady",
  pending: "startPending",
  overdue: "startOverdue",
  unscheduled: "startUnscheduled",
} as const;
const responsibilityId = "course-start-responsibility";

type Plan = z.infer<typeof courseStartResponse>;
type Course = Plan["items"][number];

function courseStartQuery(actor: string, run?: string) {
  return queryOptions({
    queryKey: ["course-start", actor, run ?? "upcoming"],
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("course_start_planning", run ? { p_course_run_id: run } : {}, {
          get: true,
        })
        .abortSignal(signal);
      if (error) throw error;
      return courseStartResponse.parse(data);
    },
    retry: false,
    refetchInterval: 30000,
  });
}

function CourseStartFacts({ course }: { course: Course }) {
  const { t, i18n } = useTranslation("readiness");
  const missing = course.missing.filter(isCourseStartCheck);
  return (
    <>
      <p className="course-start-status" data-status={course.status}>
        <strong>{t(labels[course.status])}</strong>
      </p>
      <dl className="commercial-facts course-start-facts">
        <dt>{t("startOwner")}</dt>
        <dd>{course.responsible ?? t("management")}</dd>
        {course.backup && (
          <>
            <dt>{t("startBackup")}</dt>
            <dd>{course.backup}</dd>
          </>
        )}
        {course.deadline && (
          <>
            <dt>{t("startDeadline")}</dt>
            <dd>
              {dateTime(course.deadline, i18n.language, course.time_zone)}
            </dd>
          </>
        )}
      </dl>
      {missing.length > 0 && (
        <p className="course-start-missing">
          {t("startMissing", {
            items: missing.map((code) => t(`requirements.${code}`)).join(", "),
          })}
        </p>
      )}
    </>
  );
}

function ResponsibilityForm({
  course,
  staff,
  actorKey,
}: {
  course: Course;
  staff: Plan["staff"];
  actorKey: string;
}) {
  const { t } = useTranslation("readiness");
  const online = useOnline();
  const cache = useQueryClient();
  const id = useId();
  const [draft, setDraft] = useState<{
    owner: string;
    backup: string;
    version: number;
  } | null>(null);
  const current = {
    owner: course.responsible_id ?? "",
    backup: course.backup_id ?? "",
    version: course.version,
  };
  const { owner, backup } = draft ?? current;
  const changed = owner !== current.owner || backup !== current.backup;
  const stale = draft !== null && draft.version !== current.version;
  const refresh = () =>
    cache.invalidateQueries({ queryKey: ["course-start", actorKey] });
  const save = useMutation({
    mutationFn: async (selection: NonNullable<typeof draft>) => {
      requireOnline();
      const args = courseStartInput.parse({
        p_course_run_id: course.id,
        p_responsible: selection.owner,
        p_backup: selection.backup || null,
        p_version: selection.version,
      });
      const { error } = await db().rpc("set_course_start_responsibility", args);
      if (error) throw error;
    },
    onSuccess: async () => {
      await refresh();
      setDraft(null);
    },
    onError: (error) =>
      typeof error === "object" &&
      error !== null &&
      "code" in error &&
      error.code === "40001"
        ? refresh()
        : undefined,
  });
  const hasStaff = (person: string) => staff.some(({ id }) => id === person);
  const canSave =
    online &&
    draft &&
    !save.isPending &&
    !stale &&
    changed &&
    hasStaff(owner) &&
    (!backup || hasStaff(backup)) &&
    owner !== backup;
  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (canSave) save.mutate(draft);
  }
  return (
    <form className="stack" onSubmit={submit}>
      <Field id={id + "-owner"} label={t("startOwner")}>
        <select
          id={id + "-owner"}
          required
          value={owner}
          disabled={save.isPending}
          onChange={(event) => {
            const selected = event.currentTarget.value;
            setDraft({
              ...(draft ?? current),
              owner: selected,
              backup: selected === backup ? "" : backup,
            });
          }}
        >
          <option value="">{t("startUnassigned")}</option>
          {staff.map((person) => (
            <option value={person.id} key={person.id}>
              {person.name}
            </option>
          ))}
        </select>
      </Field>
      <Field id={id + "-backup"} label={t("startBackup")}>
        <select
          id={id + "-backup"}
          value={backup}
          disabled={save.isPending}
          onChange={(event) =>
            setDraft({
              ...(draft ?? current),
              backup: event.currentTarget.value,
            })
          }
        >
          <option value="">{t("management")}</option>
          {staff
            .filter((person) => person.id !== owner)
            .map((person) => (
              <option value={person.id} key={person.id}>
                {person.name}
              </option>
            ))}
        </select>
      </Field>
      {stale ? (
        <>
          <Notice kind="error">{t("startChanged")}</Notice>
          <Button
            type="button"
            variant="secondary"
            disabled={save.isPending}
            onClick={() => {
              setDraft(null);
              save.reset();
            }}
          >
            {t("startUseCurrent")}
          </Button>
        </>
      ) : (
        save.isError && <Notice kind="error">{t("startSaveError")}</Notice>
      )}
      <div className="page-actions">
        <Button type="submit" disabled={!canSave}>
          {t("startSave")}
        </Button>
      </div>
    </form>
  );
}

export function CourseStartPanel({
  actor,
  run,
}: {
  actor: string;
  run?: string;
}) {
  const { t } = useTranslation("readiness");
  const query = useQuery(courseStartQuery(actor, run));
  const first = query.data?.items[0];
  const { hash } = useLocation();
  const responsibility = useRef<HTMLDetailsElement>(null);
  const canEdit =
    query.isSuccess && query.data.can_manage && Boolean(run && first);
  useEffect(() => {
    const target = responsibility.current;
    if (canEdit && hash === `#${responsibilityId}` && target) {
      target.open = true;
      target.querySelector("summary")?.focus();
    }
  }, [canEdit, hash, run]);
  return (
    <section className="panel" aria-label={t("courseStart")}>
      <h2>{t("courseStart")}</h2>
      {query.isPending ? (
        <Loading />
      ) : query.isError ? (
        <ErrorState retry={() => void query.refetch()} />
      ) : run && first ? (
        <>
          <CourseStartFacts course={first} />
          {canEdit && (
            <details
              ref={responsibility}
              id={responsibilityId}
              className="course-start-responsibility"
            >
              <summary>{t("startEditResponsibility")}</summary>
              <ResponsibilityForm
                key={`${actor}:${first.id}`}
                actorKey={actor}
                course={first}
                staff={query.data.staff}
              />
            </details>
          )}
        </>
      ) : query.data.items.length ? (
        <ul className="stack course-start-list">
          {query.data.items.map((course) => (
            <li key={course.id}>
              <Link to={`/courses?run=${course.id}#course-preparation`}>
                {course.title}
              </Link>
              <CourseStartFacts course={course} />
              {query.data.can_manage && (
                <Link
                  className="text-link"
                  to={`/readiness/${course.id}#${responsibilityId}`}
                  aria-label={t("startEditCourseResponsibility", {
                    course: course.title,
                  })}
                >
                  {t("startEditResponsibility")}
                </Link>
              )}
            </li>
          ))}
        </ul>
      ) : (
        <p>{t("startNoOpen")}</p>
      )}
    </section>
  );
}
