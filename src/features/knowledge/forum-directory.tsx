/** Search and browse the authorized article and discussion lists from one directory. */
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useSearchParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { LockKeyhole, Pin } from "lucide-react";
import { ErrorState, Field, Loading } from "../../components/common";
import {
  categoriesQuery,
  forumListQuery,
  knowledgeAccessQuery,
  wikiListQuery,
} from "./api";
import { KnowledgeListSearch } from "./list-filters";
import "./i18n";
import "./knowledge.css";

export function ForumDirectory({ actor }: { actor: string }) {
  const { t, i18n } = useTranslation("knowledge");
  const [params, setParams] = useSearchParams();
  const search = params.get("q") ?? "";
  const [input, setInput] = useState(search);
  const kind = params.get("type") ?? "";
  const locale = params.get("language") ?? "";
  const category = params.get("category") ?? "";
  const archived = params.get("archived") === "1";
  const access = useQuery(knowledgeAccessQuery(actor));
  const enabled = access.isSuccess && access.data.can_author;
  const forumCategories = useQuery({
    ...categoriesQuery(actor, "forum"),
    enabled,
  });
  const wikiCategories = useQuery({
    ...categoriesQuery(actor, "wiki"),
    enabled,
  });
  const categories = [
    ...(kind === "article" ? [] : (forumCategories.data ?? [])),
    ...(kind === "discussion" ? [] : (wikiCategories.data ?? [])),
  ].filter((item) => !item.archived);
  const chosenCategory = categories.find(({ id }) => id === category);
  const showDiscussions = kind !== "article" && chosenCategory?.kind !== "wiki";
  const showArticles =
    kind !== "discussion" && chosenCategory?.kind !== "forum";
  const discussions = useQuery({
    ...forumListQuery(
      actor,
      search,
      chosenCategory?.kind === "forum" ? category : "",
      archived && access.data?.can_moderate_forum === true,
    ),
    enabled: enabled && showDiscussions,
  });
  const articles = useQuery({
    ...wikiListQuery(
      actor,
      search,
      locale,
      chosenCategory?.kind === "wiki" ? category : "",
      archived && access.data?.can_publish_wiki === true,
    ),
    enabled: enabled && showArticles,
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
    (showDiscussions && discussions.isPending) ||
    (showArticles && articles.isPending);
  const failed =
    (showDiscussions && discussions.isError) ||
    (showArticles && articles.isError);
  const updateFilter = (key: string, value: string) => {
    const next = new URLSearchParams(params);
    if (value) next.set(key, value);
    else next.delete(key);
    if (key === "type") next.delete("category");
    setParams(next, { replace: true });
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
    setParams(next);
  };
  const german = i18n.language.startsWith("de");
  return (
    <aside className="knowledge-directory panel">
      <KnowledgeListSearch
        kind="combined"
        draft={input}
        onDraftChange={setInput}
        onSearch={(value) => updateFilter("q", value)}
      />
      <details className="knowledge-directory-filters">
        <summary>{t("knowledgeFilters")}</summary>
        <Field id="knowledge-entry-type" label={t("entryType")}>
          <select
            value={kind}
            onChange={(event) => updateFilter("type", event.target.value)}
          >
            <option value="">{t("all")}</option>
            <option value="discussion">{t("threadType")}</option>
            <option value="article">{t("articleType")}</option>
          </select>
        </Field>
        <Field id="knowledge-category" label={t("category")}>
          <select
            value={chosenCategory?.id ?? ""}
            onChange={(event) => updateFilter("category", event.target.value)}
          >
            <option value="">{t("all")}</option>
            {categories.map((item) => (
              <option key={item.id} value={item.id}>
                {german ? item.label_de : item.label_en} ·{" "}
                {t(item.kind === "wiki" ? "articleType" : "threadType")}
              </option>
            ))}
          </select>
        </Field>
        {showArticles && (
          <Field id="knowledge-language" label={t("language")}>
            <select
              value={locale}
              onChange={(event) => updateFilter("language", event.target.value)}
            >
              <option value="">{t("all")}</option>
              <option value="de">Deutsch</option>
              <option value="en">English</option>
            </select>
          </Field>
        )}
        {(access.data?.can_publish_wiki || access.data?.can_moderate_forum) && (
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
      {pending && <Loading />}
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
            return (
              <li key={`${entry.kind}:${id}`}>
                <button
                  type="button"
                  className={selected ? "is-selected" : ""}
                  aria-pressed={selected}
                  onClick={() => openEntry(isArticle, id)}
                >
                  <span>
                    <strong>{title}</strong>
                    <small>
                      {t(isArticle ? "articleType" : "threadType")} ·{" "}
                      {german ? category_label_de : category_label_en}
                    </small>
                  </span>
                  {entry.kind === "article" ? (
                    <span className="badge">{t(entry.record.status)}</span>
                  ) : (
                    <span className="forum-list-icons">
                      {entry.record.pinned && (
                        <Pin size={14} aria-label={t("pinned")} />
                      )}
                      {entry.record.locked && (
                        <LockKeyhole size={14} aria-label={t("locked")} />
                      )}
                    </span>
                  )}
                </button>
              </li>
            );
          })}
        </ul>
      ) : !pending && !failed ? (
        <p className="muted">{t("noKnowledgeResults")}</p>
      ) : null}
    </aside>
  );
}
