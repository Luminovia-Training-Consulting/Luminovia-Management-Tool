import {
  useInfiniteQuery,
  useQuery,
  useMutation,
  useQueryClient,
} from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link, useSearchParams } from "react-router-dom";
import { z } from "zod";
import { Button } from "../../components/ui/button";
import {
  ErrorState,
  Loading,
  Notice,
  PageHeading,
} from "../../components/common";
import { dateTime } from "../../lib/dates";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { requireOnline, useOnline } from "../../lib/online";
import { db } from "../../lib/supabase";
import { useAuth } from "../auth/auth-context";
import { closeoutCopy } from "./course-closeout-i18n";
import { InternalLmsRoute } from "./internal-lms-route";
import {
  courseCloseoutFollowupSchema,
  trainingEscalationDetailSchema,
} from "./course-closeout-schema";

type Task = z.infer<typeof courseCloseoutFollowupSchema>;
type State = Exclude<Task["state"], "cancelled">;

const cursorSchema = z.object({
  at: z.iso.datetime({ offset: true }),
  id: z.uuid(),
});
const overviewSchema = z.object({
  items: z
    .array(
      courseCloseoutFollowupSchema
        .pick({ title: true, state: true, due_at: true, time_zone: true })
        .extend({
          id: z.uuid(),
          course_title: z.string(),
        }),
    )
    .max(30),
  next_cursor: cursorSchema.nullable(),
});

/** Review authorised closeout tasks without loading unrelated workbench data. */
function FollowupOverview() {
  const { i18n, t } = useTranslation();
  const german = i18n.language.startsWith("de");
  const actor = useAuth().session!.user.id;
  const query = useInfiniteQuery({
    queryKey: ["course-closeout-followups", actor],
    initialPageParam: null as z.infer<typeof cursorSchema> | null,
    queryFn: async ({ signal, pageParam }) => {
      const { data, error } = await db()
        .rpc(
          "course_closeout_followups",
          {
            p_before_at: pageParam?.at ?? null,
            p_before_id: pageParam?.id ?? null,
            p_limit: 30,
          },
          { get: true },
        )
        .abortSignal(signal);
      if (error) throw error;
      return overviewSchema.parse(data);
    },
    getNextPageParam: (page) => page.next_cursor ?? undefined,
    retry: false,
  });
  return (
    <>
      <PageHeading
        title={t("adminCloseoutFollowups")}
        description={t("adminDestination_closeoutFollowups")}
      />
      {query.isPending ? (
        <Loading />
      ) : query.isError ? (
        isDatabasePermissionDenied(query.error) ? (
          <Notice kind="error">{t("noAccess")}</Notice>
        ) : (
          <ErrorState retry={() => void query.refetch()} />
        )
      ) : query.data.pages[0].items.length === 0 ? (
        <p className="panel">
          {german
            ? "Zurzeit sind keine Aufgaben zum Kursabschluss offen."
            : "There are no outstanding course closeout tasks."}
        </p>
      ) : (
        <section
          className="panel stack"
          aria-label={t("adminCloseoutFollowups")}
        >
          <ul className="session-list">
            {query.data.pages
              .flatMap(({ items }) => items)
              .map((item) => (
                <li key={item.id}>
                  <div>
                    <Link to={`/workbench?task=${item.id}`}>{item.title}</Link>
                    <p>
                      {item.course_title} ·{" "}
                      {closeoutCopy[german ? "de" : "en"][item.state]}
                    </p>
                    {item.due_at && (
                      <small>
                        {dateTime(item.due_at, i18n.language, item.time_zone)}
                      </small>
                    )}
                  </div>
                </li>
              ))}
          </ul>
          {query.hasNextPage && (
            <Button
              variant="secondary"
              disabled={query.isFetchingNextPage}
              onClick={() => void query.fetchNextPage()}
            >
              {german ? "Weitere Aufgaben laden" : "Load more tasks"}
            </Button>
          )}
        </section>
      )}
    </>
  );
}

function Followup({
  taskId,
  escalation,
}: {
  taskId: string;
  escalation: boolean;
}) {
  const { i18n } = useTranslation();
  const de = i18n.language.startsWith("de");
  const online = useOnline();
  const actor = useAuth().session!.user.id;
  const client = useQueryClient();
  const key = ["course-closeout-followup", actor, taskId, escalation];
  const schema = courseCloseoutFollowupSchema.extend({
    description: trainingEscalationDetailSchema.shape.description.optional(),
  });
  const query = useQuery({
    queryKey: key,
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc(
          escalation
            ? "training_escalation_detail"
            : "course_closeout_followup",
          { p_task_id: taskId },
          { get: true },
        )
        .abortSignal(signal);
      if (error) throw error;
      return schema.parse(data);
    },
    retry: false,
  });
  const save = useMutation({
    mutationFn: async ({
      version,
      state,
    }: {
      version: number;
      state: State;
    }) => {
      requireOnline();
      const { data, error } = await db().rpc(
        escalation
          ? "set_training_escalation_state"
          : "set_course_closeout_followup_state",
        {
          p_task_id: taskId,
          p_state: state,
          p_version: version,
        },
      );
      if (error) throw error;
      return schema.parse(data);
    },
    onSuccess: (task) => {
      client.setQueryData(key, task);
      void client.invalidateQueries({
        queryKey: escalation ? ["training-control"] : ["course-closeout"],
      });
      if (!escalation)
        void client.invalidateQueries({
          queryKey: ["course-closeout-followups", actor],
        });
    },
  });

  if (query.isPending) return <Loading />;
  if (query.isError) return <ErrorState retry={() => void query.refetch()} />;
  const task = query.data;
  const labels = closeoutCopy[de ? "de" : "en"];
  const actions = de
    ? {
        open: "Wieder öffnen",
        doing: "In Arbeit nehmen",
        done: "Als erledigt markieren",
      }
    : { open: "Reopen", doing: "Start work", done: "Mark complete" };
  return (
    <>
      <PageHeading title={task.title} />
      <section className="panel stack">
        {!escalation && (
          <Link to="/workbench">
            {de
              ? "Zur Kursabschluss-Nachbereitung"
              : "Back to course closeout follow-up"}
          </Link>
        )}
        <p>
          <strong>{labels[task.state]}</strong>
        </p>
        {task.due_at && (
          <p>
            {de ? "Fällig am" : "Due"}{" "}
            {dateTime(task.due_at, i18n.language, task.time_zone)}
          </p>
        )}
        {task.description && <p>{task.description}</p>}
        <Link
          to={
            escalation
              ? `/courses?run=${task.course_run_id}`
              : `/courses/${task.course_run_id}/workspace#course-closeout`
          }
        >
          {escalation
            ? de
              ? "Zum Kurs"
              : "Open course"
            : de
              ? "Zum Kursabschluss"
              : "Open course closeout"}
        </Link>
        {save.isError && (
          <ErrorState
            retry={() => {
              save.reset();
              void query.refetch();
            }}
          />
        )}
        {save.isSuccess && (
          <Notice kind="success">
            {de ? "Status gespeichert." : "Status saved."}
          </Notice>
        )}
        {task.can_update && (
          <div className="page-actions">
            {(["open", "doing", "done"] as const)
              .filter((state) => state !== task.state)
              .map((state) => (
                <Button
                  type="button"
                  variant="secondary"
                  key={state}
                  disabled={!online || save.isPending}
                  onClick={() => save.mutate({ version: task.version, state })}
                >
                  {actions[state]}
                </Button>
              ))}
          </div>
        )}
      </section>
    </>
  );
}

export function CourseCloseoutFollowupRoute() {
  const [params] = useSearchParams();
  const escalation = params.has("escalation");
  const task = z
    .uuid()
    .safeParse(params.get(escalation ? "escalation" : "task"));
  // A valid training escalation may cover operational work outside the LMS.
  if (escalation && task.success)
    return (
      <Followup key={`escalation:${task.data}`} taskId={task.data} escalation />
    );

  return (
    <InternalLmsRoute>
      {task.success ? (
        <Followup
          key={`closeout:${task.data}`}
          taskId={task.data}
          escalation={false}
        />
      ) : (
        <FollowupOverview />
      )}
    </InternalLmsRoute>
  );
}
