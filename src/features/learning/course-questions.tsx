import { useId, useState } from "react";
import {
  useInfiniteQuery,
  useMutation,
  useQueryClient,
} from "@tanstack/react-query";
import { Link, useLocation, useSearchParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { z } from "zod";
import { Button } from "../../components/ui/button";
import {
  ErrorState,
  Field,
  Loading,
  NextPageError,
  Notice,
} from "../../components/common";
import { useOnline } from "../../lib/online";
import { canRetryNextPage, throwPagedReadError } from "../../lib/paged-read";
import { db } from "../../lib/supabase";
import { courseAction } from "./api";
import { courseQuestionPage } from "./course-questions-schema";
import "./i18n";

type Question = z.infer<typeof courseQuestionPage>["items"][number];

/** Each write retains the reviewed answer version until the author explicitly reopens it. */
function QuestionForm({
  course,
  question,
  onSaved,
}: {
  course: string;
  question?: Question;
  onSaved: () => void;
}) {
  const { t } = useTranslation("learning");
  const id = useId();
  const [body, setBody] = useState(question?.answer ?? "");
  const [version] = useState(question?.version ?? 0);
  const save = useMutation({
    mutationFn: () =>
      question
        ? courseAction(
            course,
            "answer",
            { id: question.id, answer: body.trim() },
            version,
          )
        : courseAction(course, "question", { body: body.trim() }),
    onSuccess: () => {
      setBody("");
      onSaved();
    },
  });
  const changed = question !== undefined && question.version !== version;
  return (
    <form
      className="space-y-2"
      onSubmit={(event) => {
        event.preventDefault();
        if (body.trim() && !changed && !save.isPending) save.mutate();
      }}
    >
      <Field id={id} label={t(question ? "answer" : "newQuestion")}>
        <textarea
          id={id}
          rows={3}
          maxLength={question ? 4000 : 2000}
          disabled={save.isPending}
          value={body}
          onChange={(event) => setBody(event.target.value)}
        />
      </Field>
      {changed && <Notice kind="error">{t("courseQuestionChanged")}</Notice>}
      {save.isError && (
        <Notice kind="error">{t("courseQuestionFailed")}</Notice>
      )}
      <Button
        type="submit"
        disabled={changed || !body.trim() || save.isPending}
      >
        {t(question ? "saveAnswer" : "ask")}
      </Button>
    </form>
  );
}

export function CourseQuestions({
  actor,
  course,
}: {
  actor: string;
  course: string;
}) {
  const { t } = useTranslation("learning");
  const online = useOnline();
  const client = useQueryClient();
  const [params] = useSearchParams();
  const { hash } = useLocation();
  const target = z.uuid().safeParse(params.get("question")).data;
  const [editing, setEditing] = useState<string>();
  const key = ["course-questions", actor, course] as const;
  const query = useInfiniteQuery({
    queryKey: [...key, target ?? null],
    enabled: online,
    retry: false,
    gcTime: 0,
    initialPageParam: null as z.infer<typeof courseQuestionPage>["next_cursor"],
    queryFn: async ({ pageParam, signal }) => {
      const { data, error, status } = await db()
        .rpc("course_questions", {
          p_run_id: course,
          p_after_at: pageParam?.at ?? null,
          p_after_id: pageParam?.id ?? null,
          p_question_id: target ?? null,
        })
        .abortSignal(signal);
      if (error) throwPagedReadError(error, status);
      return courseQuestionPage.parse(data);
    },
    getNextPageParam: (last) => last.next_cursor,
  });
  const nextFailed = canRetryNextPage(query);
  const rows = new Map(
    query.data?.pages.flatMap(({ items }) =>
      items.map((item) => [item.id, item] as const),
    ),
  );
  const refresh = () => void client.invalidateQueries({ queryKey: key });
  const allQuestionsParams = new URLSearchParams(params);
  allQuestionsParams.delete("question");
  return (
    <section
      className="panel learning-panel min-w-0 space-y-3"
      aria-label={t("questions")}
    >
      <h2>{t("questions")}</h2>
      {!online ? (
        <Notice>{t("courseQuestionsOffline")}</Notice>
      ) : query.isPending ? (
        <Loading />
      ) : query.isError && !nextFailed ? (
        <ErrorState retry={() => void query.refetch()} />
      ) : (
        <>
          <p>{t("questionHelp")}</p>
          {target && (
            <Link
              className="text-link"
              to={{ search: allQuestionsParams.toString(), hash }}
            >
              {t("courseQuestionsAll")}
            </Link>
          )}
          {rows.size === 0 && (
            <p>
              {t(target ? "courseQuestionUnavailable" : "courseQuestionsEmpty")}
            </p>
          )}
          {!target && <QuestionForm course={course} onSaved={refresh} />}
          {[...rows.values()].map((item) => (
            <article className="space-y-2" key={item.id}>
              <h3 className="preserve-text">{item.body}</h3>
              <p className="preserve-text">{item.answer || t("unanswered")}</p>
              {query.data?.pages[0]?.can_answer && (
                <Button
                  type="button"
                  variant="secondary"
                  aria-expanded={editing === item.id}
                  onClick={() =>
                    setEditing(editing === item.id ? undefined : item.id)
                  }
                >
                  {t(
                    editing === item.id
                      ? "courseQuestionCloseAnswer"
                      : "courseQuestionEditAnswer",
                  )}
                </Button>
              )}
              {query.data?.pages[0]?.can_answer && editing === item.id && (
                <QuestionForm
                  course={course}
                  question={item}
                  onSaved={() => {
                    setEditing(undefined);
                    refresh();
                  }}
                />
              )}
            </article>
          ))}
          {nextFailed ? (
            <NextPageError
              retry={() => void query.fetchNextPage({ cancelRefetch: false })}
              disabled={query.isFetching}
            />
          ) : (
            query.hasNextPage && (
              <Button
                type="button"
                variant="secondary"
                disabled={query.isFetching}
                onClick={() =>
                  void query.fetchNextPage({ cancelRefetch: false })
                }
              >
                {t("courseQuestionsMore")}
              </Button>
            )
          )}
        </>
      )}
    </section>
  );
}
