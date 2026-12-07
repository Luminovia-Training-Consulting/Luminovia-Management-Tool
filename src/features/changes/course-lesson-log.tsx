/** Class log navigation, read-only signed revisions and explicit lecturer confirmation. */
import { useRef, useState, type FormEvent } from "react";
import {
  useInfiniteQuery,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { ArrowLeft, BookOpen, CheckCircle2 } from "lucide-react";
import { Link, useSearchParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { z } from "zod";
import {
  ErrorState,
  Field,
  Loading,
  Notice,
  PageHeading,
} from "../../components/common";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { dateTime } from "../../lib/dates";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { useOnline } from "../../lib/online";
import { permissionsQuery, userRolesQuery } from "../../lib/queries";
import { useRequestKey } from "../../lib/request-key";
import { hasTeachingRole } from "../auth/internal-capabilities";
import {
  lessonLogDetailQuery,
  lessonLogKey,
  lessonLogListQuery,
  signLessonLog,
} from "./course-lesson-log-api";
import type {
  LessonLogItem,
  LessonLogScope,
  SignedLesson,
} from "./course-lesson-log-schema";
import "./course-lesson-log-i18n";
import "./delivery.css";

const descriptions = {
  own: "listDescription",
  customer: "customerDescription",
  management: "managementDescription",
} as const;

/** Keep the selected portfolio and its cursor scoped to the current account. */
function LessonLogDirectory({ actor }: { actor: string }) {
  const { t } = useTranslation("courseLessonLog");
  const roles = useQuery(userRolesQuery(actor));
  const permissions = useQuery(permissionsQuery(actor));
  const [picked, setPicked] = useState<LessonLogScope>();
  const scopes: LessonLogScope[] = [];
  if (roles.data && hasTeachingRole(roles.data)) scopes.push("own");
  if (roles.data?.includes("client")) scopes.push("customer");
  if (permissions.data?.includes("courses.manage")) scopes.push("management");
  const scope = picked && scopes.includes(picked) ? picked : scopes[0];

  return (
    <>
      <PageHeading
        title={t("title")}
        description={scope ? t(descriptions[scope]) : undefined}
        tone="mint"
      />
      {roles.isError || permissions.isError ? (
        <ErrorState
          retry={() => {
            void roles.refetch();
            void permissions.refetch();
          }}
        />
      ) : roles.isPending || permissions.isPending ? (
        <Loading />
      ) : scope ? (
        <section className="panel delivery-stack lesson-log-panel">
          {scopes.length > 1 && (
            <Field id="lesson-log-scope" label={t("scope")}>
              <select
                value={scope}
                onChange={(event) => {
                  setPicked(
                    scopes.find((option) => option === event.target.value),
                  );
                }}
              >
                {scopes.map((value) => (
                  <option key={value} value={value}>
                    {t(value)}
                  </option>
                ))}
              </select>
            </Field>
          )}
          <LessonLogList key={scope} actor={actor} scope={scope} />
        </section>
      ) : (
        <Notice>{t("unavailable")}</Notice>
      )}
    </>
  );
}

/** Show individual appointments, including multiple sessions on a single date. */
export function LessonLogList({
  actor,
  scope,
  courseRunId,
}: {
  actor: string;
  scope: LessonLogScope;
  courseRunId?: string;
}) {
  const { t, i18n } = useTranslation("courseLessonLog");
  const list = useInfiniteQuery(lessonLogListQuery(actor, scope, courseRunId));
  if (list.isPending) return <Loading />;
  if (list.isError && !list.data)
    return <ErrorState retry={() => void list.refetch()} />;
  const items = list.data.pages.flatMap(({ items }) => items);
  return (
    <>
      {items.length ? (
        <ul className="lesson-log-list">
          {items.map((item) => (
            <li key={item.session_id}>
              <div>
                <h2>{item.title}</h2>
                <p className="muted">
                  {dateTime(
                    item.scheduled_start,
                    i18n.language,
                    item.time_zone,
                  )}
                  {" – "}
                  {dateTime(item.scheduled_end, i18n.language, item.time_zone)}
                  {" · "}
                  {item.lecturer_name}
                </p>
                {item.signed && <p>{item.signed.topic}</p>}
              </div>
              <div className="lesson-log-row-actions">
                <span
                  className="badge"
                  data-tone={item.signed ? "mint" : "amber"}
                >
                  {item.signed ? t("signed") : t("pending")}
                </span>
                <Button asChild variant={item.signed ? "secondary" : "default"}>
                  <Link
                    to={`/delivery?log=${item.session_id}${courseRunId ? "&course=" + encodeURIComponent(courseRunId) : ""}`}
                    aria-label={`${item.signed ? t("open") : t("write")} · ${item.title} · ${dateTime(item.scheduled_start, i18n.language, item.time_zone)}`}
                  >
                    <BookOpen size={16} aria-hidden="true" />
                    {item.signed ? t("open") : t("write")}
                  </Link>
                </Button>
              </div>
            </li>
          ))}
        </ul>
      ) : (
        <p>{t(scope === "own" ? "emptyOwn" : "emptySigned")}</p>
      )}
      {list.isFetchNextPageError && (
        <ErrorState retry={() => void list.fetchNextPage()} />
      )}
      {list.hasNextPage && (
        <Button
          type="button"
          variant="secondary"
          disabled={list.isFetchingNextPage}
          onClick={() => void list.fetchNextPage()}
        >
          {t("more")}
        </Button>
      )}
    </>
  );
}

/** Display the actual signed content, signer and time snapshot returned by the server. */
function SignedEntry({ entry }: { entry: SignedLesson }) {
  const { t, i18n } = useTranslation("courseLessonLog");
  return (
    <article className="panel delivery-stack lesson-log-panel lesson-log-signed">
      <div className="lesson-log-receipt">
        <CheckCircle2 size={18} aria-hidden="true" />
        <p>
          {t("receipt", {
            name: entry.lecturer_name,
            date: dateTime(entry.signed_at, i18n.language, entry.time_zone),
          })}
        </p>
        <span className="badge">
          {t("version", { revision: entry.revision })}
        </span>
      </div>
      <h3>{entry.topic}</h3>
      <p className="lesson-log-text">{entry.description}</p>
      <p className="muted">
        {t("scheduled")} ·{" "}
        {dateTime(entry.scheduled_start, i18n.language, entry.time_zone)}
        {" – "}
        {dateTime(entry.scheduled_end, i18n.language, entry.time_zone)}
      </p>
    </article>
  );
}

/** Freeze the reviewed text, schedule and revision until the server confirms the signature. */
function LessonLogEditor({
  actor,
  item,
  onDone,
  onCancel,
  reload,
}: {
  actor: string;
  item: LessonLogItem;
  onDone: () => void;
  onCancel?: () => void;
  reload: () => Promise<LessonLogItem | undefined>;
}) {
  const { t } = useTranslation("courseLessonLog");
  const online = useOnline();
  const client = useQueryClient();
  const request = useRequestKey();
  const [source, setSource] = useState(item);
  const [topic, setTopic] = useState(item.signed?.topic ?? "");
  const [description, setDescription] = useState(
    item.signed?.description ?? "",
  );
  const [review, setReview] = useState<{
    topic: string;
    description: string;
  }>();
  const [reloading, setReloading] = useState(false);
  const sign = useMutation({
    mutationFn: (entry: NonNullable<typeof review>) =>
      signLessonLog(
        source,
        entry,
        request.forInput(
          JSON.stringify([
            source.session_id,
            source.expected_revision,
            source.scheduled_start,
            source.scheduled_end,
            entry,
          ]),
        ),
      ),
    onSuccess: async (signature) => {
      client.setQueryData(
        lessonLogDetailQuery(actor, source.session_id).queryKey,
        (previous) => {
          if (
            !previous ||
            (previous.signed?.revision ?? 0) >= signature.revision
          )
            return previous;
          return {
            ...previous,
            signed: signature,
            expected_revision: signature.revision,
            history: previous.signed
              ? [previous.signed, ...previous.history]
              : previous.history,
          };
        },
      );
      setReview(undefined);
      onDone();
      await client.invalidateQueries({ queryKey: lessonLogKey(actor) });
    },
  });
  const conflict =
    sign.error && "code" in sign.error && sign.error.code === "PT409";

  function preview(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const entry = { topic: topic.trim(), description: description.trim() };
    if (!entry.topic || !entry.description) return;
    sign.reset();
    setReview(entry);
  }

  return (
    <form className="panel delivery-stack lesson-log-panel" onSubmit={preview}>
      <h3>{t(item.signed ? "revise" : "editor")}</h3>
      {item.signed && <p className="muted">{t("editHint")}</p>}
      <Field id="lesson-log-topic" label={t("topic")}>
        <input
          required
          maxLength={200}
          value={topic}
          onChange={(event) => setTopic(event.target.value)}
        />
      </Field>
      <Field id="lesson-log-description" label={t("description")}>
        <textarea
          required
          maxLength={4000}
          rows={5}
          value={description}
          onChange={(event) => setDescription(event.target.value)}
        />
      </Field>
      <div className="changes-controls">
        <Button
          type="submit"
          disabled={
            !online ||
            !topic.trim() ||
            !description.trim() ||
            reloading ||
            source.expected_revision === null
          }
        >
          {t("review")}
        </Button>
        {onCancel && (
          <Button type="button" variant="ghost" onClick={onCancel}>
            {t("cancel")}
          </Button>
        )}
      </div>
      <Dialog
        open={Boolean(review)}
        onOpenChange={(open) => {
          if (!open) setReview(undefined);
        }}
        closeDisabled={sign.isPending || reloading}
        title={t("approveTitle")}
        description={t("approveDescription")}
      >
        {review && (
          <div className="delivery-stack">
            <h3>{review.topic}</h3>
            <p className="lesson-log-text">{review.description}</p>
            {sign.isError && (
              <Notice kind="error">
                {t(conflict ? "conflict" : "failure")}
              </Notice>
            )}
            <div className="changes-controls">
              {conflict ? (
                <Button
                  type="button"
                  variant="secondary"
                  disabled={reloading}
                  onClick={async () => {
                    setReloading(true);
                    try {
                      const current = await reload();
                      if (current?.can_sign) {
                        setSource(current);
                        setReview(undefined);
                        sign.reset();
                      }
                    } finally {
                      setReloading(false);
                    }
                  }}
                >
                  {t("reload")}
                </Button>
              ) : (
                <Button
                  type="button"
                  disabled={!online || sign.isPending}
                  onClick={() => sign.mutate(review)}
                >
                  {t(sign.isPending ? "working" : "approve")}
                </Button>
              )}
            </div>
          </div>
        )}
      </Dialog>
    </form>
  );
}

/** Reveal the editor only for the presently assigned author. */
function LessonLogDetail({
  actor,
  session,
}: {
  actor: string;
  session: string;
}) {
  const { t, i18n } = useTranslation("courseLessonLog");
  const detail = useQuery(lessonLogDetailQuery(actor, session));
  const [editing, setEditing] = useState(false);
  const heading = useRef<HTMLHeadingElement>(null);
  if (isDatabasePermissionDenied(detail.failureReason))
    return <Notice kind="error">{t("unavailable")}</Notice>;
  if (detail.isPending) return <Loading />;
  if (detail.isError) return <ErrorState retry={() => void detail.refetch()} />;
  const item = detail.data;

  return (
    <div className="delivery-stack lesson-log-detail">
      <header className="panel lesson-log-panel">
        <h2 ref={heading} tabIndex={-1}>
          {item.title}
        </h2>
        <p className="muted">
          {dateTime(item.scheduled_start, i18n.language, item.time_zone)}
          {" – "}
          {dateTime(item.scheduled_end, i18n.language, item.time_zone)}
          {" · "}
          {item.lecturer_name}
        </p>
      </header>
      {item.signed && <SignedEntry entry={item.signed} />}
      {item.can_sign &&
        (item.signed && !editing ? (
          <Button
            type="button"
            variant="secondary"
            onClick={() => setEditing(true)}
          >
            {t("edit")}
          </Button>
        ) : (
          <LessonLogEditor
            actor={actor}
            item={item}
            reload={async () => (await detail.refetch()).data}
            onCancel={item.signed ? () => setEditing(false) : undefined}
            onDone={() => {
              heading.current?.focus();
              setEditing(false);
            }}
          />
        ))}
      {item.history.length > 0 && (
        <details className="panel lesson-log-panel lesson-log-history">
          <summary>{t("prior")}</summary>
          {item.signed && item.signed.revision > item.history.length + 1 && (
            <p className="muted">{t("priorNotice")}</p>
          )}
          <div className="delivery-stack">
            {item.history.map((entry) => (
              <SignedEntry key={entry.revision} entry={entry} />
            ))}
          </div>
        </details>
      )}
    </div>
  );
}

/** Preserve neutral behaviour for unavailable and malformed entry bookmarks. */
export function CourseLessonLog({
  actor,
  selected,
}: {
  actor: string;
  selected: string | null;
}) {
  const { t } = useTranslation("courseLessonLog");
  const [params] = useSearchParams();
  if (selected === null) return <LessonLogDirectory actor={actor} />;
  const parsed = z.uuid().safeParse(selected);
  const course = z.uuid().safeParse(params.get("course"));
  return (
    <div className="delivery-stack">
      <PageHeading title={t("title")} tone="mint" />
      <Button asChild variant="ghost" className="lesson-log-back">
        <Link
          to={
            course.success
              ? `/courses/${course.data}/workspace#course-lesson-log`
              : "/delivery"
          }
        >
          <ArrowLeft size={16} aria-hidden="true" />
          {t("overview")}
        </Link>
      </Button>
      {parsed.success ? (
        <LessonLogDetail
          actor={actor}
          session={parsed.data.toLowerCase()}
          key={parsed.data}
        />
      ) : (
        <Notice kind="error">{t("unavailable")}</Notice>
      )}
    </div>
  );
}
