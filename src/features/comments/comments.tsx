/**
 * Comment threads with own edits/withdrawal and reasoned moderation. Load current resource
 * context separately; access errors must not present retained comments as still authorized.
 */
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { canRetryNextPage } from "../../lib/paged-read";
import { callRpc } from "../../lib/rpc";
import { orderedCursorRows } from "../../lib/cursor-rows";
import { useCallback, useId, useMemo, useRef, useState } from "react";
import {
  useInfiniteQuery,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { MessageSquare, Star } from "lucide-react";
import { useAuth } from "../auth/auth-context";
import { requireOnline, useOnline } from "../../lib/online";
import { dateTime } from "../../lib/dates";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import {
  ErrorState,
  Field,
  Loading,
  NextPageError,
  Notice,
} from "../../components/common";
import {
  commentContextQuery,
  ratingQuery,
  scores,
  type Rating,
  commentError,
  commentKeys,
  type CommentResource,
  type ResourceComment,
  resourceCommentsQuery,
} from "./api";
import "./i18n";
import "./comments.css";

function Stars({ value }: { value: Rating }) {
  const { t } = useTranslation("comments");
  return (
    <span
      className="course-stars"
      role="img"
      aria-label={t("score", { value })}
    >
      {scores.map((n) => (
        <Star
          key={n}
          size={18}
          aria-hidden="true"
          fill={n <= value ? "currentColor" : "none"}
        />
      ))}
    </span>
  );
}
function RateCourse({
  value,
  onChange,
  disabled,
}: {
  value: Rating | null;
  onChange: (value: Rating | null) => void;
  disabled: boolean;
}) {
  const { t } = useTranslation("comments");
  const name = useId();
  return (
    <fieldset className="rate-course" disabled={disabled}>
      <legend>{t("rating")}</legend>
      <div>
        {scores.map((n) => (
          <label key={n}>
            <input
              type="radio"
              name={name}
              checked={value === n}
              onChange={() => onChange(n)}
              aria-label={t("score", { value: n })}
            />
            <Star
              size={25}
              aria-hidden="true"
              fill={n <= (value ?? 0) ? "currentColor" : "none"}
            />
          </label>
        ))}
        {value !== null && (
          <Button variant="ghost" type="button" onClick={() => onChange(null)}>
            {t("clearRating")}
          </Button>
        )}
      </div>
      <small>{t("ratingHelp")}</small>
    </fieldset>
  );
}
const limitFor = (score: Rating | null) => (score ? 4992 : 5000);
function validReview(text: string, score: Rating | null) {
  return Boolean(text.trim() || score) && text.length <= limitFor(score);
}

/** Separate own editing, own withdrawal and reasoned moderation explicitly. */
type EditAction = "edit" | "withdraw" | "moderate";

/** Connect a comment row to own-edit or reasoned moderation actions. */
function CommentEntry({
  row,
  canEdit,
  canModerate,
  refresh,
}: {
  row: ResourceComment;
  canEdit: boolean;
  canModerate: boolean;
  refresh: () => Promise<unknown>;
}) {
  const { t, i18n } = useTranslation("comments");
  const online = useOnline();
  const [action, setAction] = useState<EditAction | null>(null);
  const [snapshot, setSnapshot] = useState(row);
  const [text, setText] = useState("");
  const [rating, setRating] = useState<Rating | null>(null);
  const [reason, setReason] = useState("");
  const change = useMutation({
    mutationFn: async () => {
      requireOnline();
      if (action === "edit") {
        await callRpc("edit_resource_comment", {
          p_comment_id: snapshot.id,
          p_body: text,
          ...(rating || snapshot.rating ? { p_rating: rating ?? 0 } : {}),
          p_version: snapshot.version,
        });
      } else if (action === "withdraw") {
        await callRpc("withdraw_resource_comment", {
          p_comment_id: snapshot.id,
          p_version: snapshot.version,
        });
      } else if (action === "moderate") {
        await callRpc("moderate_resource_comment", {
          p_comment_id: snapshot.id,
          p_hidden: !snapshot.hidden,
          p_reason: reason,
          p_version: snapshot.version,
        });
      } else throw new Error("comment_action_required");
    },
    onSuccess: async () => {
      await refresh();
      setAction(null);
    },
  });
  const open = (value: EditAction) => {
    // Keep the reviewed version while typing. A background refetch must not
    // silently turn a stale edit into an overwrite of somebody else's change.
    setSnapshot(row);
    setText(row.body);
    setRating(row.rating ?? null);
    setReason("");
    change.reset();
    setAction(value);
  };
  const title =
    action === "withdraw"
      ? "withdrawTitle"
      : action === "moderate"
        ? "moderation"
        : "edit";
  return (
    <li
      className={`resource-comment ${row.hidden ? "resource-comment-hidden" : ""}`}
    >
      <div className="comment-heading">
        <strong>{row.author_name}</strong>
        <time dateTime={row.created_at}>
          {dateTime(row.created_at, i18n.language, "UTC")} · UTC
        </time>
      </div>
      {row.hidden && <span className="badge">{t("hidden")}</span>}
      {!row.withdrawn && row.rating && <Stars value={row.rating} />}
      <p className="preserve-text">
        {row.withdrawn ? t("withdrawn") : row.body}
      </p>
      {row.moderation_reason && (
        <p className="muted">
          {t("reason")}: {row.moderation_reason}
        </p>
      )}
      {row.version > 1 && !row.withdrawn && <small>{t("edited")}</small>}
      {!row.withdrawn && (
        <div className="comment-actions">
          {row.mine && canEdit && (
            <Button
              variant="ghost"
              disabled={!online || change.isPending}
              onClick={() => open("edit")}
            >
              {t("edit")}
            </Button>
          )}
          {row.mine && (
            <Button
              variant="ghost"
              disabled={!online || change.isPending}
              onClick={() => open("withdraw")}
            >
              {t("withdraw")}
            </Button>
          )}
          {canModerate && (
            <Button
              variant="ghost"
              disabled={!online || change.isPending}
              onClick={() => open("moderate")}
            >
              {t(row.hidden ? "restore" : "hide")}
            </Button>
          )}
        </div>
      )}
      <Dialog
        open={action !== null}
        onOpenChange={(value) => {
          if (!value && !change.isPending) setAction(null);
        }}
        title={t(title)}
        description={t(
          action === "withdraw"
            ? "withdrawHelp"
            : action === "moderate"
              ? "moderationHelp"
              : "help",
        )}
      >
        <form
          onSubmit={(event) => {
            event.preventDefault();
            change.mutate();
          }}
        >
          {action === "edit" && (
            <RateCourse
              value={rating}
              onChange={setRating}
              disabled={change.isPending}
            />
          )}
          {action === "edit" && (
            <Field id={`edit-comment-${row.id}`} label={t("body")}>
              <textarea
                id={`edit-comment-${row.id}`}
                required={!rating}
                maxLength={limitFor(rating)}
                rows={6}
                disabled={change.isPending}
                value={text}
                onChange={(event) => setText(event.target.value)}
              />
            </Field>
          )}
          {action === "moderate" && (
            <Field id={`moderate-comment-${row.id}`} label={t("reason")}>
              <textarea
                id={`moderate-comment-${row.id}`}
                required
                maxLength={1000}
                rows={4}
                disabled={change.isPending}
                value={reason}
                onChange={(event) => setReason(event.target.value)}
              />
            </Field>
          )}
          {action === "edit" && text.length > limitFor(rating) && (
            <Notice kind="error">
              {t("tooLong", { limit: limitFor(rating) })}
            </Notice>
          )}
          <div className="comment-actions">
            <Button
              disabled={
                !online ||
                change.isPending ||
                (action === "edit" && !validReview(text, rating)) ||
                (action === "moderate" && !reason.trim())
              }
            >
              {t(
                action === "withdraw"
                  ? "withdraw"
                  : action === "moderate"
                    ? snapshot.hidden
                      ? "restore"
                      : "hide"
                    : "save",
              )}
            </Button>
            <Button
              type="button"
              variant="secondary"
              disabled={change.isPending}
              onClick={() => setAction(null)}
            >
              {t("cancel")}
            </Button>
          </div>
          {change.isError && (
            <Notice kind="error">{t(commentError(change.error))}</Notice>
          )}
        </form>
      </Dialog>
    </li>
  );
}

/** Load authorized pages and preserve request/version safeguards during mutations. */
function CommentThread({
  actor,
  active = true,
  kind,
  resourceId,
}: {
  actor: string;
  active?: boolean;
  kind: CommentResource;
  resourceId: string;
}) {
  const { t } = useTranslation("comments");
  const heading = useId();
  const online = useOnline();
  const cache = useQueryClient();
  const access = useQuery({
    ...commentContextQuery(actor, kind, resourceId),
    enabled: active,
  });
  const comments = useInfiniteQuery({
    ...resourceCommentsQuery(actor, kind, resourceId),
    enabled: active && access.isSuccess,
  });
  const [text, setText] = useState("");
  const [rating, setRating] = useState<Rating | null>(null);
  const retry = useRef<{ text: string; key: string } | null>(null);
  const refresh = useCallback(async () => {
    await Promise.all([
      cache.invalidateQueries({
        queryKey: commentKeys.rating(actor, kind, resourceId),
      }),
      cache.invalidateQueries({
        queryKey: commentKeys.list(actor, kind, resourceId),
      }),
    ]);
    await cache.invalidateQueries({
      queryKey: commentKeys.context(actor, kind, resourceId),
    });
  }, [actor, cache, kind, resourceId]);
  const send = useMutation({
    mutationFn: async () => {
      requireOnline();
      if (!validReview(text, rating)) throw new Error("comment_required");
      const fingerprint = JSON.stringify([text, rating]);
      if (!retry.current || retry.current.text !== fingerprint)
        retry.current = { text: fingerprint, key: crypto.randomUUID() };
      return await callRpc<string>("add_resource_comment", {
        p_kind: kind,
        p_id: resourceId,
        p_body: text,
        ...(rating ? { p_rating: rating } : {}),
        p_request_id: retry.current.key,
      });
    },
    onSuccess: async () => {
      setText("");
      setRating(null);
      retry.current = null;
      await refresh();
    },
  });
  const pages = comments.data?.pages;
  const canEdit = access.data?.can_post ?? false;
  const canModerate = access.data?.can_moderate ?? false;
  const entries = useMemo(() => {
    const rows = orderedCursorRows(pages, "descending");
    return rows.length ? (
      <ol className="comment-list">
        {rows.map((row) => (
          <CommentEntry
            key={row.id}
            row={row}
            canEdit={canEdit}
            canModerate={canModerate}
            refresh={refresh}
          />
        ))}
      </ol>
    ) : null;
  }, [pages, canEdit, canModerate, refresh]);
  if (access.isPending) return <Loading />;
  if (access.isError)
    return isDatabasePermissionDenied(access.error) ? (
      <p className="muted">{t("denied")}</p>
    ) : (
      <ErrorState retry={() => void access.refetch()} />
    );
  const retryNext = canRetryNextPage(comments);
  if (comments.isError && !retryNext)
    return isDatabasePermissionDenied(comments.error) ? (
      <p className="muted">{t("denied")}</p>
    ) : (
      <ErrorState retry={() => void comments.refetch()} />
    );
  return (
    <section className="panel resource-comments" aria-labelledby={heading}>
      <h2 id={heading}>
        <MessageSquare aria-hidden="true" size={22} /> {t("title")}
      </h2>
      <p className="muted">{t("help")}</p>
      {access.data.can_post ? (
        <form
          onSubmit={(event) => {
            event.preventDefault();
            send.mutate();
          }}
        >
          <RateCourse
            value={rating}
            disabled={send.isPending}
            onChange={(value) => {
              setRating(value);
              send.reset();
            }}
          />
          <Field id={`comment-${kind}-${resourceId}`} label={t("body")}>
            <textarea
              id={`comment-${kind}-${resourceId}`}
              rows={4}
              placeholder={t("example")}
              required={!rating}
              maxLength={limitFor(rating)}
              disabled={send.isPending}
              value={text}
              onChange={(event) => {
                setText(event.target.value);
                send.reset();
              }}
            />
          </Field>
          {text.length > limitFor(rating) && (
            <Notice kind="error">
              {t("tooLong", { limit: limitFor(rating) })}
            </Notice>
          )}
          <Button
            disabled={!online || send.isPending || !validReview(text, rating)}
          >
            {t(send.isPending ? "sending" : "send")}
          </Button>
          {send.isError && (
            <Notice kind="error">{t(commentError(send.error))}</Notice>
          )}
          {send.isSuccess && <Notice>{t("posted")}</Notice>}
        </form>
      ) : (
        <p>{t("archived")}</p>
      )}
      <Button
        type="button"
        variant="ghost"
        disabled={comments.isFetching}
        onClick={() => void refresh()}
      >
        {t("refresh")}
      </Button>
      {comments.isPending ? (
        <Loading />
      ) : entries ? (
        entries
      ) : (
        <p className="comment-empty">{t("empty")}</p>
      )}
      {retryNext ? (
        <NextPageError
          disabled={!online || comments.isFetching}
          retry={() => void comments.fetchNextPage({ cancelRefetch: false })}
        />
      ) : (
        comments.hasNextPage && (
          <Button
            variant="secondary"
            disabled={!online || comments.isFetching}
            onClick={() =>
              void comments.fetchNextPage({ cancelRefetch: false })
            }
          >
            {t("older")}
          </Button>
        )
      )}
    </section>
  );
}

/**
 * Check current resource context before showing an interactive thread. Remount on resource/actor
 * navigation so private drafts cannot cross contexts.
 */
export function ResourceComments({
  active = true,
  kind,
  resourceId,
}: {
  kind: CommentResource;
  resourceId: string;
  active?: boolean;
}) {
  const { session } = useAuth();
  if (!session) return null;
  return (
    <CommentThread
      key={`${session.user.id}:${kind}:${resourceId}`}
      actor={session.user.id}
      active={active}
      kind={kind}
      resourceId={resourceId}
    />
  );
}

type ExchangeProps = { kind: CommentResource; resourceId: string };
export function CourseExchange(props: ExchangeProps) {
  const { session } = useAuth();
  const actor = session?.user.id;
  return actor ? (
    <ExchangePanel
      key={JSON.stringify([actor, props.kind, props.resourceId])}
      actor={actor}
      {...props}
    />
  ) : null;
}
function ExchangePanel({
  actor,
  kind,
  resourceId,
}: ExchangeProps & { actor: string }) {
  const { t, i18n } = useTranslation("comments");
  const id = useId();
  const [expanded, setExpanded] = useState(false);
  const [visited, setVisited] = useState(false);
  const summary = useQuery(ratingQuery(actor, kind, resourceId));
  if (summary.isError && isDatabasePermissionDenied(summary.error)) return null;
  const stats = summary.isSuccess ? summary.data : null;
  return (
    <section className="panel course-exchange">
      <div className="exchange-header">
        <div>
          <strong>
            <MessageSquare size={20} aria-hidden="true" />
            {t("title")}
          </strong>
          {stats && (
            <span className="exchange-score">
              {stats.count ? (
                <>
                  <Star aria-hidden="true" size={16} fill="currentColor" />
                  {t(stats.count === 1 ? "single" : "average", {
                    value: (stats.points / stats.count).toLocaleString(
                      i18n.language,
                      { maximumFractionDigits: 1 },
                    ),
                    count: stats.count,
                  })}
                </>
              ) : (
                t("noRating")
              )}
            </span>
          )}
        </div>
        <Button
          type="button"
          variant="secondary"
          aria-expanded={expanded}
          aria-controls={id}
          onClick={() => {
            setVisited(true);
            setExpanded(!expanded);
          }}
        >
          {t(expanded ? "close" : "open")}
        </Button>
      </div>
      <div id={id} hidden={!expanded}>
        {visited && (
          <ResourceComments
            kind={kind}
            resourceId={resourceId}
            active={expanded}
          />
        )}
      </div>
    </section>
  );
}
