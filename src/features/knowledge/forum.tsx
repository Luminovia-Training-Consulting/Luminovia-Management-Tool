import { nativeRead } from "../../lib/native-read";
/**
 * Forum threads, replies, accepted answers, subscriptions and visible moderation. Wait for
 * server confirmation and invalidate only the affected query scopes.
 */
import { useRequestKey } from "../../lib/request-key";
import {
  type Ref,
  useEffect,
  useImperativeHandle,
  useRef,
  useState,
} from "react";
import { useSearchParams } from "react-router-dom";
import { useForm } from "react-hook-form";
import { z } from "zod";
import { zodResolver } from "@hookform/resolvers/zod";
import type { JSONContent } from "@tiptap/react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  ArrowLeft,
  Bell,
  CheckCircle2,
  Flag,
  LockKeyhole,
  MessageCircle,
  Pencil,
  Pin,
  Plus,
  Settings2,
  Trash2,
} from "lucide-react";
import { useAuth } from "../auth/auth-context";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { dateTime } from "../../lib/dates";
import { db } from "../../lib/supabase";
import { requireOnline, useOnline } from "../../lib/online";
import { profileQuery } from "../../lib/queries";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { PageNotFound } from "../../components/page-not-found";
import {
  ErrorState,
  Field,
  Loading,
  Notice,
  PageHeading,
} from "../../components/common";
import {
  categoriesQuery,
  forumPostsQuery,
  forumReportsQuery,
  forumThreadQuery,
  knowledgeAccessQuery,
  knowledgeKeys,
  refreshForumMetadata,
  refreshForumPostWrite,
} from "./api";
import { contentIsValid, documentText, emptyDocument } from "./content";
import type { ForumPost, ForumThread, KnowledgeCategory } from "./types";
import { KnowledgeEditor } from "./editor-loader";
import { KnowledgeDocument } from "./reader";
import { ForumMetadataEditor } from "./forum-metadata";
import { CategoryManager } from "./categories";
import { ForumDirectory } from "./forum-directory";
import "./i18n";
import "./knowledge.css";

// Match the server cap, which counts deleted post tombstones as well.
const maxThreadPosts = 500;

const threadId = /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;

/** Validate form input locally; the server independently enforces permissions, references and business-state constraints. */
const threadSchema = z.object({
  title: z.string().trim().min(1).max(200),
  category: z.string().min(1),
});

/** Create a validated thread and normalized first post through the server contract. */
function CreateThread({
  actor,
  categories,
  selectedCategory,
  onDone,
  onCancel,
}: {
  actor: string;
  categories: KnowledgeCategory[];
  selectedCategory: string | null;
  onDone: (id: string) => void;
  onCancel: () => void;
}) {
  const { t, i18n } = useTranslation("knowledge");
  const common = useTranslation().t;
  const online = useOnline();
  const client = useQueryClient();
  const [content, setContent] = useState<JSONContent>(emptyDocument);
  const [contentError, setContentError] = useState(false);
  const form = useForm<z.infer<typeof threadSchema>>({
    resolver: zodResolver(threadSchema),
    defaultValues: {
      title: "",
      category:
        categories.find(
          (item) => item.id === selectedCategory && !item.archived,
        )?.id ??
        categories.find((item) => !item.archived)?.id ??
        "",
    },
  });
  const create = useMutation({
    mutationFn: async (values: z.infer<typeof threadSchema>) => {
      requireOnline();
      setContentError(false);
      if (!contentIsValid(content)) {
        setContentError(true);
        throw new Error("content_invalid");
      }
      const { data, error } = await db().rpc("create_forum_thread", {
        p_category_id: values.category,
        p_title: values.title,
        p_content: content,
      });
      if (error || !data) throw error ?? new Error("unconfirmed");
      return data as string;
    },
    onSuccess: async (id) => {
      await client.invalidateQueries({
        queryKey: knowledgeKeys.forumList(actor),
      });
      onDone(id);
    },
  });
  return (
    <form
      className="panel knowledge-write"
      noValidate
      onSubmit={form.handleSubmit((values) => create.mutate(values))}
    >
      <h2>{t("newThread")}</h2>
      <p>{t("threadHint")}</p>
      <Field
        id="forum-title"
        label={t("title")}
        error={Boolean(form.formState.errors.title)}
      >
        <input
          id="forum-title"
          {...form.register("title")}
          maxLength={200}
          disabled={create.isPending}
        />
      </Field>
      <Field
        id="forum-category"
        label={t("category")}
        error={Boolean(form.formState.errors.category)}
      >
        <select
          id="forum-category"
          {...form.register("category")}
          disabled={create.isPending}
        >
          <option value="">{t("category")}</option>
          {categories
            .filter((item) => !item.archived)
            .map((item) => (
              <option key={item.id} value={item.id}>
                {i18n.language.startsWith("de") ? item.label_de : item.label_en}
              </option>
            ))}
        </select>
      </Field>
      <KnowledgeEditor
        value={content}
        onChange={setContent}
        label={t("content")}
        disabled={create.isPending}
      />
      <div className="form-actions">
        <Button disabled={!online || create.isPending}>{t("newThread")}</Button>
        <Button
          type="button"
          variant="ghost"
          onClick={onCancel}
          disabled={create.isPending}
        >
          {common("cancel")}
        </Button>
      </div>
      {contentError && <Notice kind="error">{t("contentLimit")}</Notice>}
      {create.isError && !contentError && (
        <Notice kind="error">{t("saveFailed")}</Notice>
      )}
    </form>
  );
}

/** Keep reply content local until the server confirms posting. */
function ReplyForm({
  actor,
  thread,
  ref,
  quoting,
  full,
  onStartDiscussion,
  onReplyPending,
}: {
  actor: string;
  thread: ForumThread;
  ref: Ref<{ append: (text: string) => void }>;
  quoting: boolean;
  full: boolean;
  onStartDiscussion: () => void;
  onReplyPending: (pending: boolean) => void;
}) {
  const { t } = useTranslation("knowledge");
  const online = useOnline();
  const client = useQueryClient();
  const [content, setContent] = useState<JSONContent>(emptyDocument);
  const [contentError, setContentError] = useState(false);
  const [generation, setGeneration] = useState(0);
  const [quoteLimit, setQuoteLimit] = useState(false);
  const contentRef = useRef<JSONContent>(emptyDocument);
  useImperativeHandle(
    ref,
    () => ({
      append: (text) => {
        const candidate: JSONContent = {
          type: "doc",
          content: [
            ...(contentRef.current.content ?? []),
            {
              type: "blockquote",
              content: [
                { type: "paragraph", content: [{ type: "text", text }] },
              ],
            },
            { type: "paragraph" },
          ],
        };
        const nodes = (value: JSONContent): number =>
          1 + (value.content ?? []).reduce((n, child) => n + nodes(child), 0);
        if (!contentIsValid(candidate) || nodes(candidate) > 1500) {
          setQuoteLimit(true);
          return;
        }
        contentRef.current = candidate;
        setQuoteLimit(false);
        setContent(candidate);
        setGeneration((value) => value + 1);
      },
    }),
    [],
  );
  const retry = useRequestKey();
  const reply = useMutation({
    onMutate: () => onReplyPending(true),
    onSettled: () => onReplyPending(false),
    mutationFn: async () => {
      requireOnline();
      setContentError(false);
      if (!contentIsValid(content)) {
        setContentError(true);
        throw new Error("content_invalid");
      }
      const signature = JSON.stringify(content);
      const retryId = retry.forInput(signature);
      const { data, error } = await db().rpc("add_forum_post", {
        p_thread_id: thread.id,
        p_content: content,
        p_client_id: retryId,
      });
      if (error || !data) throw error ?? new Error("unconfirmed");
    },
    onSuccess: async () => {
      await refreshForumPostWrite(client, actor, thread.id);
      contentRef.current = emptyDocument;
      setContent(emptyDocument);
      setGeneration((value) => value + 1);
      retry.clear();
    },
  });
  return (
    <form
      className="knowledge-reply panel"
      onSubmit={(event) => {
        event.preventDefault();
        if (!full && !quoting && !reply.isPending) reply.mutate();
      }}
    >
      <h3>{t("reply")}</h3>
      {full && <Notice>{t("threadFull")}</Notice>}
      <KnowledgeEditor
        key={generation}
        value={content}
        onChange={(value) => {
          contentRef.current = value;
          setContent(value);
        }}
        label={t("reply")}
        disabled={full || reply.isPending || quoting}
      />
      <div className="form-actions">
        {full ? (
          <Button
            type="button"
            variant="secondary"
            disabled={!online}
            onClick={onStartDiscussion}
          >
            {t("newThread")}
          </Button>
        ) : (
          <Button disabled={!online || reply.isPending || quoting}>
            {t(reply.isPending ? "replying" : "postReply")}
          </Button>
        )}
      </div>
      {reply.isSuccess && <Notice>{t("replySent")}</Notice>}
      {(contentError || quoteLimit) && (
        <Notice kind="error">{t("contentLimit")}</Notice>
      )}
      {reply.isError && !contentError && !full && (
        <Notice kind="error">{t("replyFailed")}</Notice>
      )}
    </form>
  );
}

/** Render a permitted post with own-edit and applicable moderation/answer actions. */
function ForumPostView({
  actor,
  thread,
  post,
  index,
  canModerate,
  zone,
  onQuote,
  quoteDisabled,
  acceptedAnswerRef,
}: {
  actor: string;
  thread: ForumThread;
  post: ForumPost;
  index: number;
  canModerate: boolean;
  zone: string;
  onQuote: (id: string) => void;
  quoteDisabled: boolean;
  acceptedAnswerRef?: Ref<HTMLElement>;
}) {
  const { t, i18n } = useTranslation("knowledge");
  const common = useTranslation().t;
  const online = useOnline();
  const client = useQueryClient();
  const [editing, setEditing] = useState<ForumPost | null>(null);
  const [draft, setDraft] = useState<JSONContent>(post.content);
  const [deleting, setDeleting] = useState(false);
  const [reporting, setReporting] = useState(false);
  const [reason, setReason] = useState("");
  const [contentError, setContentError] = useState(false);
  const refreshPosts = () => refreshForumPostWrite(client, actor, thread.id);
  const edit = useMutation({
    mutationFn: async () => {
      requireOnline();
      setContentError(false);
      if (!editing || !contentIsValid(draft)) {
        setContentError(true);
        throw new Error("content_invalid");
      }
      const { error } = await db().rpc("edit_forum_post", {
        p_post_id: editing.id,
        p_content: draft,
        p_expected_version: editing.version,
      });
      if (error) throw error;
    },
    onSuccess: async () => {
      await refreshPosts();
      setEditing(null);
    },
  });
  const remove = useMutation({
    mutationFn: async () => {
      requireOnline();
      const { error } = await db().rpc("delete_forum_post", {
        p_post_id: post.id,
      });
      if (error) throw error;
    },
    onSuccess: async () => {
      await refreshPosts();
      setDeleting(false);
    },
  });
  const accept = useMutation({
    mutationFn: async () => {
      requireOnline();
      const { error } = await db().rpc("accept_forum_answer", {
        p_thread_id: thread.id,
        p_post_id: thread.accepted_post_id === post.id ? null : post.id,
      });
      if (error) throw error;
    },
    onSuccess: () => refreshForumMetadata(client, actor, thread.id),
  });
  const report = useMutation({
    mutationFn: async () => {
      requireOnline();
      if (reason.trim().length < 5 || reason.trim().length > 2000)
        throw new Error("invalid_reason");
      const { error } = await db().rpc("report_forum_post", {
        p_post_id: post.id,
        p_reason: reason.trim(),
      });
      if (error) throw error;
    },
    onSuccess: async () => {
      await client.invalidateQueries({
        queryKey: forumReportsQuery(actor).queryKey,
        exact: true,
      });
      setReporting(false);
      setReason("");
    },
  });
  const canEdit =
    !post.deleted_at &&
    !thread.archived &&
    !thread.locked &&
    post.author_id === actor;
  const canDelete =
    !post.deleted_at &&
    (canModerate ||
      (post.author_id === actor && !thread.locked && !thread.archived));
  return (
    <article
      className={`forum-post panel ${thread.accepted_post_id === post.id ? "forum-accepted" : ""}`}
      data-post-id={post.id}
      ref={acceptedAnswerRef}
      tabIndex={acceptedAnswerRef ? -1 : undefined}
      aria-label={acceptedAnswerRef ? t("accepted") : undefined}
    >
      <header>
        <div>
          <strong>{post.author_name}</strong>
          <small>
            <time dateTime={post.created_at}>
              {dateTime(post.created_at, i18n.language, zone)}
            </time>
            {post.edited_at ? ` · ${t("postEdited")}` : ""}
          </small>
        </div>
        {thread.accepted_post_id === post.id && (
          <span className="badge">
            <CheckCircle2 size={15} />
            {t("accepted")}
          </span>
        )}
      </header>
      {post.deleted_at ? (
        <p className="muted">{t("postDeleted")}</p>
      ) : (
        <KnowledgeDocument
          key={`${post.id}:${post.version}`}
          value={post.content}
          label={t("content")}
        />
      )}
      <div className="forum-post-actions">
        {!post.deleted_at && !thread.locked && !thread.archived && (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            disabled={!online || quoteDisabled}
            onClick={() => onQuote(post.id)}
          >
            {t("quoteReply")}
          </Button>
        )}
        {index > 0 &&
          !post.deleted_at &&
          (thread.owner_id === actor || canModerate) && (
            <Button
              variant="ghost"
              size="sm"
              onClick={() => accept.mutate()}
              disabled={!online || accept.isPending}
            >
              <CheckCircle2 size={15} />
              {t(
                thread.accepted_post_id === post.id
                  ? "clearAccepted"
                  : "acceptAnswer",
              )}
            </Button>
          )}
        {canEdit && (
          <Button
            variant="ghost"
            size="sm"
            onClick={() => {
              setDraft(post.content);
              setEditing(post);
              setContentError(false);
              edit.reset();
            }}
            disabled={!online}
          >
            <Pencil size={14} />
            {t("editPost")}
          </Button>
        )}
        {canDelete && (
          <Button
            variant="ghost"
            size="sm"
            onClick={() => {
              setDeleting(true);
              remove.reset();
            }}
            disabled={!online}
          >
            <Trash2 size={14} />
            {t("deletePost")}
          </Button>
        )}
        {!post.deleted_at && (
          <Button
            variant="ghost"
            size="sm"
            onClick={() => {
              report.reset();
              setReporting(true);
            }}
            disabled={!online}
          >
            <Flag size={14} />
            {t("report")}
          </Button>
        )}
      </div>
      {(accept.isError || remove.isError) && (
        <Notice kind="error">{t("actionFailed")}</Notice>
      )}
      {report.isSuccess && <Notice>{t("reported")}</Notice>}
      <Dialog
        open={editing !== null}
        closeDisabled={edit.isPending}
        onOpenChange={(next) => {
          if (!next) setEditing(null);
        }}
        title={t("editPost")}
        description={t("threadHint")}
      >
        <form
          onSubmit={(event) => {
            event.preventDefault();
            if (online && !edit.isPending) edit.mutate();
          }}
        >
          <KnowledgeEditor
            key={editing?.version ?? "none"}
            value={draft}
            onChange={setDraft}
            label={t("content")}
            disabled={edit.isPending}
          />
          <div className="form-actions">
            <Button disabled={!online || edit.isPending}>
              {common("save")}
            </Button>
          </div>
          {contentError && <Notice kind="error">{t("contentLimit")}</Notice>}
          {edit.isError && !contentError && (
            <Notice kind="error">{t("saveFailed")}</Notice>
          )}
        </form>
      </Dialog>
      <Dialog
        open={deleting}
        closeDisabled={remove.isPending}
        onOpenChange={setDeleting}
        title={t("deleteConfirm")}
        description={t("deleteHint")}
      >
        <p className="knowledge-delete-preview">{documentText(post.content)}</p>
        <div className="form-actions">
          <Button
            variant="secondary"
            onClick={() => setDeleting(false)}
            disabled={remove.isPending}
          >
            {common("cancel")}
          </Button>
          <Button
            variant="danger"
            onClick={() => remove.mutate()}
            disabled={!online || remove.isPending}
          >
            {t("deletePost")}
          </Button>
        </div>
        {remove.isError && <Notice kind="error">{t("actionFailed")}</Notice>}
      </Dialog>
      <Dialog
        open={reporting}
        closeDisabled={report.isPending}
        onOpenChange={setReporting}
        title={t("reportTitle")}
        description={t("reportHint")}
      >
        <form
          onSubmit={(event) => {
            event.preventDefault();
            if (online && !report.isPending) report.mutate();
          }}
        >
          <Field id={`report-${post.id}`} label={t("reportReason")}>
            <textarea
              id={`report-${post.id}`}
              rows={4}
              value={reason}
              onChange={(event) => setReason(event.target.value)}
              disabled={report.isPending}
              minLength={5}
              maxLength={2000}
              required
            />
          </Field>
          <Button disabled={!online || report.isPending}>
            {t("reportSend")}
          </Button>
          {report.isError && <Notice kind="error">{t("actionFailed")}</Notice>}
        </form>
      </Dialog>
    </article>
  );
}

/** Refresh post bodies when the thread revision changes and preserve ongoing drafts. */
function ForumThreadView({
  actor,
  thread: value,
  canModerate,
  onBack,
  onStartDiscussion,
}: {
  actor: string;
  thread: ForumThread;
  canModerate: boolean;
  onBack: () => void;
  onStartDiscussion: () => void;
}) {
  const { t, i18n } = useTranslation("knowledge");
  const online = useOnline();
  const client = useQueryClient();
  const { id } = value;
  const postsOptions = forumPostsQuery(actor, id);
  const posts = useQuery(postsOptions);
  const observedRevision = useRef(value.updated_at);
  useEffect(() => {
    if (observedRevision.current !== value.updated_at) {
      observedRevision.current = value.updated_at;
      void client.invalidateQueries({
        queryKey: forumPostsQuery(actor, id).queryKey,
        exact: true,
      });
    }
  }, [actor, client, id, value.updated_at]);
  const profile = useQuery(profileQuery(actor));
  const [moderating, setModerating] = useState(false);
  const [replyPending, setReplyPending] = useState(false);
  const replyRef = useRef<{ append: (text: string) => void }>(null);
  const titleRef = useRef<HTMLHeadingElement>(null);
  const acceptedAnswerRef = useRef<HTMLElement>(null);
  // An authorised thread takes focus after its posts mount so mobile users
  // do not lose their position when the directory becomes hidden.
  useEffect(() => {
    if (posts.isSuccess) titleRef.current?.focus();
  }, [posts.isSuccess]);
  const quote = useMutation({
    mutationFn: async (postId: string) => {
      requireOnline();
      let text = await nativeRead<string>("forum_quote", {
        p_thread_id: id,
        p_post_id: postId,
      });
      if (!import.meta.env.PORTAL_STORAGE_ONLY && text === undefined) {
        const { data, error } = await db()
          .rpc("forum_posts", { p_thread_id: id })
          .select("content")
          .eq("id", postId)
          .is("deleted_at", null)
          .maybeSingle();
        if (error || !data) throw error ?? new Error("unavailable");
        text = documentText(data.content).trim();
      }
      if (!text) throw new Error("unavailable");
      return text;
    },
    onSuccess: (text) => replyRef.current?.append(text),
  });
  const subscription = useMutation({
    mutationFn: async () => {
      requireOnline();
      const { error } = await db().rpc("subscribe_forum_thread", {
        p_thread_id: id,
        p_subscribed: !value.subscribed,
      });
      if (error) throw error;
    },
    onSuccess: () => refreshForumMetadata(client, actor, id),
  });
  const moderate = useMutation({
    mutationFn: async (field: "locked" | "pinned" | "archived") => {
      requireOnline();
      const { error } = await db().rpc("moderate_forum_thread", {
        p_thread_id: id,
        p_locked: field === "locked" ? !value.locked : null,
        p_pinned: field === "pinned" ? !value.pinned : null,
        p_archived: field === "archived" ? !value.archived : null,
      });
      if (error) throw error;
    },
    onSuccess: () => refreshForumMetadata(client, actor, id),
  });
  if (isDatabasePermissionDenied(posts.failureReason)) return <PageNotFound />;
  if (posts.isPending) return <Loading />;
  if (posts.isError) return <ErrorState retry={() => void posts.refetch()} />;
  const full = posts.data.length >= maxThreadPosts;
  const acceptedAnswer = posts.data.find(
    (post) => post.id === value.accepted_post_id && !post.deleted_at,
  );
  const category = i18n.language.startsWith("de")
    ? value.category_label_de
    : value.category_label_en;
  return (
    <>
      <section className="panel forum-thread-header">
        <Button
          className="knowledge-mobile-back"
          variant="ghost"
          onClick={onBack}
        >
          <ArrowLeft size={16} aria-hidden="true" />
          {t("forumBack")}
        </Button>
        <div className="forum-thread-flags">
          {category && (
            <span className="discussion-note" data-tone="violet">
              {category}
            </span>
          )}
          {value.pinned && (
            <span className="discussion-note" data-tone="blue">
              <Pin size={13} aria-hidden="true" />
              {t("pinned")}
            </span>
          )}
          {value.locked && (
            <span className="discussion-note" data-tone="amber">
              <LockKeyhole size={13} aria-hidden="true" />
              {t("locked")}
            </span>
          )}
          {value.archived && (
            <span className="discussion-note" data-tone="violet">
              {t("archived")}
            </span>
          )}
        </div>
        <h2 ref={titleRef} tabIndex={-1}>
          {value.title}
        </h2>
        <p className="knowledge-byline">
          {t("author", { name: value.owner_name })} ·{" "}
          {t("replies", { count: Number(value.post_count) })}
        </p>
        <div className="forum-thread-controls">
          {acceptedAnswer && (
            <Button
              variant="secondary"
              size="sm"
              className="discussion-answer-action"
              onClick={() => acceptedAnswerRef.current?.focus()}
            >
              <CheckCircle2 size={16} aria-hidden="true" />
              {t("viewAcceptedAnswer")}
            </Button>
          )}
          {(canModerate ||
            (value.owner_id === actor && !value.locked && !value.archived)) && (
            <ForumMetadataEditor actor={actor} thread={value} />
          )}
          <Button
            variant="secondary"
            size="sm"
            onClick={() => subscription.mutate()}
            disabled={!online || subscription.isPending}
          >
            <Bell size={15} />
            {t(value.subscribed ? "unsubscribe" : "subscribe")}
          </Button>
          {canModerate && (
            <Button
              variant="ghost"
              size="sm"
              onClick={() => setModerating(true)}
            >
              <Settings2 size={15} />
              {t("moderate")}
            </Button>
          )}
        </div>
        {subscription.isError && (
          <Notice kind="error">{t("actionFailed")}</Notice>
        )}
      </section>
      <div className="forum-post-list">
        {posts.data.map((post, index) => (
          <ForumPostView
            key={post.id}
            actor={actor}
            thread={value}
            post={post}
            index={index}
            canModerate={canModerate}
            zone={profile.data?.time_zone ?? "Europe/Berlin"}
            onQuote={(postId) => quote.mutate(postId)}
            quoteDisabled={full || quote.isPending || replyPending}
            acceptedAnswerRef={
              acceptedAnswer?.id === post.id ? acceptedAnswerRef : undefined
            }
          />
        ))}
      </div>
      {quote.isError && <Notice kind="error">{t("quoteUnavailable")}</Notice>}
      {value.archived ? (
        <Notice>{t("archivedHint")}</Notice>
      ) : value.locked ? (
        <Notice>{t("closedHint")}</Notice>
      ) : (
        <ReplyForm
          actor={actor}
          thread={value}
          ref={replyRef}
          quoting={quote.isPending}
          full={full}
          onStartDiscussion={onStartDiscussion}
          onReplyPending={setReplyPending}
        />
      )}
      <Dialog
        open={moderating}
        closeDisabled={moderate.isPending}
        onOpenChange={setModerating}
        title={t("moderate")}
        description={value.title}
      >
        <div className="knowledge-moderation-actions">
          {(["pinned", "locked", "archived"] as const).map((field) => (
            <Button
              key={field}
              variant="secondary"
              disabled={!online || moderate.isPending}
              onClick={() => moderate.mutate(field)}
            >
              {t(
                field === "pinned"
                  ? value.pinned
                    ? "unpin"
                    : "pin"
                  : field === "locked"
                    ? value.locked
                      ? "unlock"
                      : "lock"
                    : value.archived
                      ? "unarchive"
                      : "archive",
              )}
            </Button>
          ))}
        </div>
        {moderate.isError && <Notice kind="error">{t("actionFailed")}</Notice>}
      </Dialog>
    </>
  );
}

/** Display permitted moderation reports and their explicit handling. */
function Reports({
  actor,
  open,
  onOpenChange,
  onThread,
}: {
  actor: string;
  open: boolean;
  onOpenChange: (value: boolean) => void;
  onThread: (id: string) => void;
}) {
  const { t } = useTranslation("knowledge");
  const online = useOnline();
  const client = useQueryClient();
  const reports = useQuery({ ...forumReportsQuery(actor), enabled: open });
  const resolve = useMutation({
    mutationFn: async ({ id, resolved }: { id: string; resolved: boolean }) => {
      requireOnline();
      const { error } = await db().rpc("resolve_forum_report", {
        p_report_id: id,
        p_resolved: resolved,
      });
      if (error) throw error;
    },
    onSuccess: () =>
      client.invalidateQueries({
        queryKey: forumReportsQuery(actor).queryKey,
        exact: true,
      }),
  });
  return (
    <Dialog
      open={open}
      onOpenChange={onOpenChange}
      title={t("reports")}
      description={t("reportsHint")}
    >
      {reports.isPending ? (
        <Loading />
      ) : reports.isError ? (
        <ErrorState retry={() => void reports.refetch()} />
      ) : reports.data.length ? (
        <ul className="forum-reports-list">
          {reports.data.map((report) => (
            <li key={report.id}>
              <span className="badge">
                {t(report.status === "resolved" ? "resolved" : "openReport")}
              </span>
              <p>{report.reason}</p>
              <small>{report.reporter_name}</small>
              <div className="form-actions">
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() => {
                    onOpenChange(false);
                    onThread(report.thread_id);
                  }}
                >
                  {t("viewThread")}
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={!online || resolve.isPending}
                  onClick={() =>
                    resolve.mutate({
                      id: report.id,
                      resolved: report.status !== "resolved",
                    })
                  }
                >
                  {t(report.status === "resolved" ? "reopenReport" : "resolve")}
                </Button>
              </div>
            </li>
          ))}
        </ul>
      ) : (
        <p>{t("noReports")}</p>
      )}
      {resolve.isError && <Notice kind="error">{t("actionFailed")}</Notice>}
    </Dialog>
  );
}

/** Coordinate category/thread selection, search and authorized forum moderation. */
export function ForumPage() {
  const { t } = useTranslation("knowledge");
  const online = useOnline();
  const { session } = useAuth();
  const actor = session!.user.id;
  const access = useQuery(knowledgeAccessQuery(actor));
  const categories = useQuery({
    ...categoriesQuery(actor),
    enabled: Boolean(access.data?.can_author),
  });
  const [params, setParams] = useSearchParams();
  const id = params.get("thread");
  const validThread = id !== null && threadId.test(id);
  // Resolve the selected thread before mounting its content or loading posts.
  // A missing thread and a refused read must have the same outward behavior.
  const thread = useQuery({
    ...forumThreadQuery(actor, id ?? ""),
    enabled: validThread && access.isSuccess && access.data.can_author,
    refetchInterval: 10000,
  });
  const writing = params.has("compose");
  const [managing, setManaging] = useState(false);
  const [reports, setReports] = useState(false);
  const forumHeading = useRef<HTMLHeadingElement>(null);
  const select = (nextId: string | null, compose = false) => {
    const next = new URLSearchParams(params);
    if (compose) next.set("compose", "1");
    else next.delete("compose");
    if (nextId) next.set("thread", nextId);
    else next.delete("thread");
    setParams(next);
  };
  if (access.isPending) return <Loading />;
  if (access.isError) return <ErrorState retry={() => void access.refetch()} />;
  if (!access.data?.can_author) return <PageNotFound />;
  if (id !== null && !writing) {
    if (
      !validThread ||
      isDatabasePermissionDenied(thread.failureReason) ||
      (thread.isSuccess && !thread.data)
    )
      return <PageNotFound />;
    if (thread.isPending) return <Loading />;
    if (thread.isError)
      return <ErrorState retry={() => void thread.refetch()} />;
  }
  return (
    <>
      <PageHeading
        title={t("forum")}
        description={t("forumIntro")}
        tone="violet"
        headingRef={forumHeading}
        headingTabIndex={-1}
        action={
          <div className="knowledge-page-actions forum-page-actions">
            <div className="knowledge-create-actions">
              <Button onClick={() => select(null, true)} disabled={!online}>
                <Plus size={17} aria-hidden="true" />
                {t("newThread")}
              </Button>
            </div>
            {access.data.can_moderate_forum && (
              <div className="knowledge-manage-actions">
                <Button variant="ghost" onClick={() => setReports(true)}>
                  <Flag size={15} aria-hidden="true" />
                  {t("reports")}
                </Button>
                <Button variant="ghost" onClick={() => setManaging(true)}>
                  <Settings2 size={15} aria-hidden="true" />
                  {t("manageCategories")}
                </Button>
              </div>
            )}
          </div>
        }
      />
      <div
        className={`knowledge-workspace ${id || writing ? "knowledge-has-selection" : ""}`}
      >
        <ForumDirectory actor={actor} />
        <div className="knowledge-main">
          {writing ? (
            categories.isPending ? (
              <Loading />
            ) : categories.isError ? (
              <ErrorState retry={() => void categories.refetch()} />
            ) : categories.data?.some((item) => !item.archived) ? (
              <CreateThread
                actor={actor}
                categories={categories.data}
                selectedCategory={params.get("category")}
                onDone={select}
                onCancel={() => select(null)}
              />
            ) : (
              <Notice>{t("categoryMissing")}</Notice>
            )
          ) : id && thread.data ? (
            <ForumThreadView
              key={id}
              actor={actor}
              thread={thread.data}
              canModerate={access.data.can_moderate_forum}
              onStartDiscussion={() => select(null, true)}
              onBack={() => {
                forumHeading.current?.focus();
                select(null);
              }}
            />
          ) : (
            <div className="panel knowledge-welcome knowledge-unified-welcome">
              <MessageCircle size={42} />
              <h2>{t("chooseThread")}</h2>
            </div>
          )}
        </div>
      </div>
      {access.data.can_moderate_forum && (
        <>
          <CategoryManager
            actor={actor}
            open={managing}
            onOpenChange={setManaging}
          />
          <Reports
            actor={actor}
            open={reports}
            onOpenChange={setReports}
            onThread={select}
          />
        </>
      )}
    </>
  );
}
