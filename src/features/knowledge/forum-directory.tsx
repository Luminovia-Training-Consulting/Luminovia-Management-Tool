/** Browse authorized forum discussions, preserve URL filters and recover unavailable categories. */
import { DismissiblePanel } from "../../components/dismissible-panel";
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
  Search,
} from "lucide-react";
import { ErrorState, Field, Loading } from "../../components/common";
import { Button } from "../../components/ui/button";
import { categoriesQuery, forumListQuery, knowledgeAccessQuery } from "./api";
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

/** Keep server searches in browser history and display the authorized result order. */
export function ForumDirectory({ actor }: { actor: string }) {
  const { t, i18n } = useTranslation("knowledge");
  const headingId = useId();
  const searchId = useId();
  const [params, setParams] = useSearchParams();
  const { hash } = useLocation();
  const navigate = useNavigate();
  const search = params.get("q") ?? "";
  const [draft, setDraft] = useState({ search, input: search });
  // An unsubmitted draft belongs to the URL it was entered on.
  if (draft.search !== search) setDraft({ search, input: search });
  const category = params.get("category") ?? "";
  const archived = params.get("archived") === "1";
  const access = useQuery(knowledgeAccessQuery(actor));
  const enabled = access.isSuccess && access.data.can_author;
  const forumCategories = useQuery({
    ...categoriesQuery(actor),
    enabled,
  });
  const categories = forumCategories.isSuccess
    ? forumCategories.data.filter((item) => !item.archived)
    : [];
  const chosenCategory = categories.find(({ id }) => id === category);
  // A category bookmark must never fall through to an unfiltered list.
  const unresolvedCategory = Boolean(category && !chosenCategory);
  const categoryPending = unresolvedCategory && forumCategories.isPending;
  const categoryFailed = unresolvedCategory && forumCategories.isError;
  const categoryUnavailable = unresolvedCategory && forumCategories.isSuccess;
  const showDiscussions = enabled && !unresolvedCategory;
  const canViewArchived = access.data?.can_moderate_forum === true;
  const discussions = useQuery({
    ...forumListQuery(
      actor,
      search,
      chosenCategory?.id ?? "",
      archived && canViewArchived,
    ),
    enabled: showDiscussions,
  });
  // The SQL projection already orders by pinned state, timestamp and thread ID.
  const entries =
    showDiscussions && discussions.isSuccess ? discussions.data : [];
  const pending = categoryPending || (showDiscussions && discussions.isPending);
  const failed = showDiscussions && discussions.isError;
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
    navigateFilters(next);
  };
  const clearDiscussionFilters = () => {
    const next = new URLSearchParams(params);
    for (const key of ["q", "category", "archived"]) next.delete(key);
    setDraft({ search, input: "" });
    navigateFilters(next);
  };
  const openThread = (id: string) => {
    const next = new URLSearchParams(params);
    next.delete("compose");
    next.delete("view");
    next.delete("page");
    next.set("thread", id);
    if (next.toString() !== params.toString()) setParams(next);
  };
  const german = i18n.language.startsWith("de");
  const activeFilters = [
    ...(chosenCategory
      ? [
          {
            key: "category",
            label: german ? chosenCategory.label_de : chosenCategory.label_en,
          },
        ]
      : []),
    ...(archived && canViewArchived
      ? [{ key: "archived", label: t("archived") }]
      : []),
  ];
  return (
    <aside
      className="knowledge-directory panel discussion-directory"
      aria-labelledby={headingId}
    >
      <h2 className="discussion-directory-title" id={headingId}>
        <MessageCircle size={19} aria-hidden="true" />
        {t("forumDiscussions")}
      </h2>
      <form
        className="knowledge-search"
        onSubmit={(event) => {
          event.preventDefault();
          updateFilter("q", draft.input.trim());
        }}
      >
        <Field id={searchId} label={t("searchForum")}>
          <input
            id={searchId}
            type="search"
            value={draft.input}
            onChange={(event) =>
              setDraft({ search, input: event.target.value })
            }
            maxLength={200}
          />
        </Field>
        <Button
          type="submit"
          variant="ghost"
          size="icon"
          aria-label={t("search")}
        >
          <Search size={18} aria-hidden="true" />
        </Button>
      </form>
      <DismissiblePanel className="knowledge-directory-filters">
        <summary>
          {t("knowledgeFilters")}
          {activeFilters.length > 0 && ` (${activeFilters.length})`}
        </summary>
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
              </option>
            ))}
          </select>
        </Field>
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
      </DismissiblePanel>
      {(search || activeFilters.length > 0) && (
        <ul
          className="knowledge-active-filters"
          aria-label={t("knowledgeFilters")}
        >
          {search && (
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
        <ErrorState retry={() => void forumCategories.refetch()} />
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
      {failed && <ErrorState retry={() => void discussions.refetch()} />}
      {entries.length ? (
        <ul className="knowledge-item-list">
          {entries.map((thread) => {
            const { id, title, category_label_de, category_label_en } = thread;
            const selected = params.get("thread") === id;
            return (
              <li key={id}>
                <button
                  type="button"
                  className={selected ? "is-selected" : ""}
                  aria-pressed={selected}
                  onClick={() => openThread(id)}
                >
                  <span className="discussion-card-copy">
                    <strong>{title}</strong>{" "}
                    <span>
                      <small>
                        {german ? category_label_de : category_label_en} ·{" "}
                        {t("replies", { count: Number(thread.post_count) })}
                      </small>{" "}
                      <DiscussionCardNotes thread={thread} />
                    </span>
                  </span>
                </button>
              </li>
            );
          })}
        </ul>
      ) : !pending && !failed && !unresolvedCategory ? (
        <div className="discussion-directory-empty">
          <MessageCircle size={24} aria-hidden="true" />
          <p role="status">
            {t(
              search || activeFilters.length ? "noForumMatches" : "forumEmpty",
            )}
          </p>
          {(search || activeFilters.length > 0) && (
            <Button
              type="button"
              variant="secondary"
              onClick={clearDiscussionFilters}
            >
              {t("resetFilters", { ns: "translation" })}
            </Button>
          )}
        </div>
      ) : null}
    </aside>
  );
}
