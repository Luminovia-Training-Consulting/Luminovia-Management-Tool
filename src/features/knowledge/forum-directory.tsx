/** Browse discussions and show article results in the explicit article workspace. */
import { Fragment, useId, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useLocation, useNavigate, useSearchParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import {
  Archive,
  Bell,
  CheckCircle2,
  LockKeyhole,
  MessageCircle,
  Pin,
} from "lucide-react";
import { ErrorState, Field, Loading } from "../../components/common";
import { Button } from "../../components/ui/button";
import {
  categoriesQuery,
  forumListQuery,
  knowledgeAccessQuery,
  wikiListQuery,
} from "./api";
import { KnowledgeListSearch } from "./list-filters";
import type { ForumThread } from "./types";
import "./i18n";
import "./knowledge.css";

/** Use the existing actor-scoped projection to label important discussion states. */
function DiscussionCardNotes({ thread }: { thread: ForumThread }) {
  const { t } = useTranslation("knowledge");
  const states = [
    thread.pinned ? { label: "pinned", tone: "blue", Icon: Pin } : null,
    thread.accepted_post_id
      ? { label: "accepted", tone: "mint", Icon: CheckCircle2 }
      : null,
    thread.archived
      ? { label: "archived", tone: "violet", Icon: Archive }
      : null,
    thread.locked
      ? { label: "locked", tone: "amber", Icon: LockKeyhole }
      : null,
    thread.subscribed
      ? { label: "forumSubscribed", tone: "blue", Icon: Bell }
      : null,
  ].filter((state) => state !== null);
  if (!states.length) return null;

  return (
    <span className="discussion-card-notes">
      {states.map(({ label, tone, Icon }) => (
        <Fragment key={label}>
          {" "}
          <span className="discussion-note" data-tone={tone}>
            <Icon size={13} aria-hidden="true" />
            {t(label)}
          </span>
        </Fragment>
      ))}
    </span>
  );
}

/** Keep server search and filter selection in the URL while displaying the permitted result list. */
export function ForumDirectory({
  actor,
  discussionsOnly = false,
}: {
  actor: string;
  discussionsOnly?: boolean;
}) {
  const { t, i18n } = useTranslation("knowledge");
  const headingId = useId();
  const [params, setParams] = useSearchParams();
  const { hash } = useLocation();
  const navigate = useNavigate();
  const search = params.get("q") ?? "";
  const [draft, setDraft] = useState({ search, input: search });
  // An unsubmitted draft belongs to the URL it was entered on.
  if (draft.search !== search) setDraft({ search, input: search });
  const kind = discussionsOnly ? null : params.get("type");
  const locale = params.get("language");
  const category = params.get("category") ?? "";
  const archived = params.get("archived") === "1";
  const allowDiscussions = kind !== "article";
  const allowArticles = !discussionsOnly && kind !== "discussion";
  const access = useQuery(knowledgeAccessQuery(actor));
  const enabled = access.isSuccess && access.data.can_author;
  const forumCategories = useQuery({
    ...categoriesQuery(actor, "forum"),
    enabled: enabled && allowDiscussions,
  });
  const wikiCategories = useQuery({
    ...categoriesQuery(actor, "wiki"),
    enabled: enabled && allowArticles,
  });
  const categoryQueries = [
    ...(allowDiscussions ? [forumCategories] : []),
    ...(allowArticles ? [wikiCategories] : []),
  ];
  const categories = categoryQueries
    .flatMap((query) => (query.isSuccess ? query.data : []))
    .filter((item) => !item.archived);
  const chosenCategory = categories.find(({ id }) => id === category);
  // A category bookmark must never fall through to an unfiltered list.
  const unresolvedCategory = Boolean(category && !chosenCategory);
  const categoryPending =
    unresolvedCategory && categoryQueries.some((query) => query.isPending);
  const categoryFailed =
    unresolvedCategory &&
    !categoryPending &&
    categoryQueries.some((query) => query.isError);
  const categoryUnavailable =
    unresolvedCategory && !categoryPending && !categoryFailed;
  const showDiscussions =
    enabled &&
    !unresolvedCategory &&
    allowDiscussions &&
    chosenCategory?.kind !== "wiki";
  const showArticles =
    enabled &&
    !unresolvedCategory &&
    allowArticles &&
    chosenCategory?.kind !== "forum";
  const discussions = useQuery({
    ...forumListQuery(
      actor,
      search,
      chosenCategory?.kind === "forum" ? category : "",
      archived && access.data?.can_moderate_forum === true,
    ),
    enabled: showDiscussions,
  });
  const articles = useQuery({
    ...wikiListQuery(
      actor,
      search,
      locale === "de" || locale === "en" ? locale : "",
      chosenCategory?.kind === "wiki" ? category : "",
      archived && access.data?.can_publish_wiki === true,
    ),
    enabled: showArticles,
  });
  const entries = [
    ...(showDiscussions && discussions.isSuccess
      ? discussions.data.map((record) => ({
          kind: "discussion" as const,
          record,
        }))
      : []),
    ...(showArticles && articles.isSuccess
      ? articles.data.map((record) => ({ kind: "article" as const, record }))
      : []),
  ].sort((a, b) => {
    const pinnedA = a.kind === "discussion" && a.record.pinned;
    const pinnedB = b.kind === "discussion" && b.record.pinned;
    return (
      Number(pinnedB) - Number(pinnedA) ||
      b.record.updated_at.localeCompare(a.record.updated_at)
    );
  });
  const pending =
    categoryPending ||
    (showDiscussions && discussions.isPending) ||
    (showArticles && articles.isPending);
  const failed =
    (showDiscussions && discussions.isError) ||
    (showArticles && articles.isError);
  const navigateFilters = (next: URLSearchParams) => {
    if (next.toString() !== params.toString())
      void navigate(
        { search: next.toString(), hash },
        { preventScrollReset: true },
      );
  };
  const updateFilter = (key: string, value: string) => {
    const next = new URLSearchParams(params);
    if (value) next.set(key, value);
    else next.delete(key);
    if (key === "type") next.delete("category");
    navigateFilters(next);
  };
  const clearDiscussionFilters = () => {
    const next = new URLSearchParams(params);
    for (const key of ["q", "category", "archived"]) next.delete(key);
    setDraft({ search, input: "" });
    navigateFilters(next);
  };
  const openEntry = (isArticle: boolean, id: string) => {
    const next = new URLSearchParams(params);
    next.delete("compose");
    if (isArticle) {
      next.set("view", "articles");
      next.set("page", id);
      next.delete("thread");
    } else {
      next.delete("view");
      next.delete("page");
      next.set("thread", id);
    }
    if (next.toString() !== params.toString()) setParams(next);
  };
  const german = i18n.language.startsWith("de");
  const canViewArchived =
    access.data?.can_moderate_forum ||
    (!discussionsOnly && access.data?.can_publish_wiki);
  const activeFilters = [
    ...(kind === "discussion" || kind === "article"
      ? [
          {
            key: "type",
            label: t(kind === "article" ? "articleType" : "threadType"),
          },
        ]
      : []),
    ...(chosenCategory
      ? [
          {
            key: "category",
            label: german ? chosenCategory.label_de : chosenCategory.label_en,
          },
        ]
      : []),
    ...(showArticles && (locale === "de" || locale === "en")
      ? [{ key: "language", label: locale === "de" ? "Deutsch" : "English" }]
      : []),
    ...(archived && canViewArchived
      ? [{ key: "archived", label: t("archived") }]
      : []),
  ];
  const activeSearch = discussionsOnly && search;
  return (
    <aside
      className={`knowledge-directory panel${discussionsOnly ? " discussion-directory" : ""}`}
      aria-labelledby={discussionsOnly ? headingId : undefined}
    >
      {discussionsOnly && (
        <h2 className="discussion-directory-title" id={headingId}>
          <MessageCircle size={19} aria-hidden="true" />
          {t("forumDiscussions")}
        </h2>
      )}
      <KnowledgeListSearch
        kind={discussionsOnly ? "forum" : "combined"}
        draft={draft.input}
        onDraftChange={(input) => setDraft({ search, input })}
        onSearch={(value) => updateFilter("q", value)}
      />
      <details className="knowledge-directory-filters">
        <summary>
          {t("knowledgeFilters")}
          {activeFilters.length > 0 && ` (${activeFilters.length})`}
        </summary>
        {!discussionsOnly && (
          <Field id="knowledge-entry-type" label={t("entryType")}>
            <select
              value={kind === "article" || kind === "discussion" ? kind : ""}
              onChange={(event) => updateFilter("type", event.target.value)}
            >
              <option value="">{t("all")}</option>
              <option value="discussion">{t("threadType")}</option>
              <option value="article">{t("articleType")}</option>
            </select>
          </Field>
        )}
        <Field id="knowledge-category" label={t("category")}>
          <select
            value={category}
            onChange={(event) => updateFilter("category", event.target.value)}
          >
            <option value="">{t("all")}</option>
            {unresolvedCategory && (
              <option value={category} disabled>
                {categoryPending
                  ? t("loading", { ns: "translation" })
                  : t("selectedCategoryUnavailable")}
              </option>
            )}
            {categories.map((item) => (
              <option key={item.id} value={item.id}>
                {german ? item.label_de : item.label_en}
                {!discussionsOnly &&
                  ` · ${t(item.kind === "wiki" ? "articleType" : "threadType")}`}
              </option>
            ))}
          </select>
        </Field>
        {showArticles && (
          <Field id="knowledge-language" label={t("language")}>
            <select
              value={locale === "de" || locale === "en" ? locale : ""}
              onChange={(event) => updateFilter("language", event.target.value)}
            >
              <option value="">{t("all")}</option>
              <option value="de">Deutsch</option>
              <option value="en">English</option>
            </select>
          </Field>
        )}
        {canViewArchived && (
          <label className="checkbox-label">
            <input
              type="checkbox"
              checked={archived}
              onChange={(event) =>
                updateFilter("archived", event.target.checked ? "1" : "")
              }
            />
            {t("includeArchived")}
          </label>
        )}
      </details>
      {(activeSearch || activeFilters.length > 0) && (
        <ul
          className="knowledge-active-filters"
          aria-label={t("knowledgeFilters")}
        >
          {activeSearch && (
            <li>
              <Button
                type="button"
                variant="ghost"
                size="sm"
                aria-label={t("clearForumSearch", { search })}
                onClick={() => updateFilter("q", "")}
              >
                {search} <span aria-hidden="true">×</span>
              </Button>
            </li>
          )}
          {activeFilters.map(({ key, label }) => (
            <li key={key}>
              <Button
                type="button"
                variant="ghost"
                size="sm"
                aria-label={t("removeKnowledgeFilter", { label })}
                onClick={() => updateFilter(key, "")}
              >
                {label} <span aria-hidden="true">×</span>
              </Button>
            </li>
          ))}
        </ul>
      )}
      {pending && <Loading />}
      {categoryFailed && (
        <ErrorState
          retry={() => {
            for (const query of categoryQueries)
              if (query.isError) void query.refetch();
          }}
        />
      )}
      {categoryUnavailable && (
        <p role="status" className="muted">
          {t("selectedCategoryUnavailable")}
        </p>
      )}
      {(categoryFailed || categoryUnavailable) && (
        <Button
          type="button"
          variant="ghost"
          onClick={() => updateFilter("category", "")}
        >
          {t("clearCategoryFilter")}
        </Button>
      )}
      {failed && (
        <ErrorState
          retry={() => {
            if (showDiscussions && discussions.isError)
              void discussions.refetch();
            if (showArticles && articles.isError) void articles.refetch();
          }}
        />
      )}
      {entries.length ? (
        <ul className="knowledge-item-list">
          {entries.map((entry) => {
            const isArticle = entry.kind === "article";
            const { id, title, category_label_de, category_label_en } =
              entry.record;
            const selected = params.get(isArticle ? "page" : "thread") === id;
            const titleId = `${headingId}-title-${id}`;
            const metadataId = `${headingId}-metadata-${id}`;
            return (
              <li key={`${entry.kind}:${id}`}>
                <button
                  type="button"
                  className={selected ? "is-selected" : ""}
                  aria-pressed={selected}
                  aria-labelledby={discussionsOnly ? titleId : undefined}
                  aria-describedby={discussionsOnly ? metadataId : undefined}
                  onClick={() => openEntry(isArticle, id)}
                >
                  <span className="discussion-card-copy">
                    <strong id={discussionsOnly ? titleId : undefined}>
                      {title}
                    </strong>
                    <span id={discussionsOnly ? metadataId : undefined}>
                      <small>
                        {!discussionsOnly &&
                          `${t(isArticle ? "articleType" : "threadType")} · `}
                        {german ? category_label_de : category_label_en}
                        {entry.kind === "discussion" && (
                          <>
                            {" "}
                            ·{" "}
                            {t("replies", {
                              count: Number(entry.record.post_count),
                            })}
                          </>
                        )}
                      </small>
                      {discussionsOnly && entry.kind === "discussion" && (
                        <>
                          {" "}
                          <DiscussionCardNotes thread={entry.record} />
                        </>
                      )}
                    </span>
                  </span>
                  {entry.kind === "article" ? (
                    <span className="badge">{t(entry.record.status)}</span>
                  ) : !discussionsOnly ? (
                    <span className="forum-list-icons">
                      {entry.record.pinned && (
                        <Pin size={14} aria-label={t("pinned")} />
                      )}
                      {entry.record.locked && (
                        <LockKeyhole size={14} aria-label={t("locked")} />
                      )}
                    </span>
                  ) : null}
                </button>
              </li>
            );
          })}
        </ul>
      ) : !pending && !failed && !unresolvedCategory ? (
        discussionsOnly ? (
          <div className="discussion-directory-empty">
            <MessageCircle size={24} aria-hidden="true" />
            <p role="status">
              {t(
                activeSearch || activeFilters.length
                  ? "noForumMatches"
                  : "forumEmpty",
              )}
            </p>
            {(activeSearch || activeFilters.length > 0) && (
              <Button
                type="button"
                variant="secondary"
                onClick={clearDiscussionFilters}
              >
                {t("resetFilters", { ns: "translation" })}
              </Button>
            )}
          </div>
        ) : (
          <p className="muted">{t("noKnowledgeResults")}</p>
        )
      ) : null}
    </aside>
  );
}
