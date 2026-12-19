/**
 * Bell menu, complete inbox and personal notification preferences. Preview/history share
 * appropriate caches while confirmed read state and version conflicts remain visible.
 */
import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useMemo,
  useState,
} from "react";
import { Link } from "react-router-dom";
import {
  useInfiniteQuery,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { useTranslation } from "react-i18next";
import {
  categoryUnreadCounts,
  notificationCategory,
  notificationMayShowOffline,
  type NotificationCategory,
} from "./categories";
import { isGuestOnly, isParticipantOnly } from "../auth/guest-navigation";
import { PushSettings } from "./push-settings";
import {
  usePreferenceEditorData,
  usePreferenceReload,
} from "./preference-read";
import { PreferenceSaveControls } from "./preference-save-controls";
import { useAuth } from "../auth/auth-context";
import { DashboardCustomization } from "../dashboard/layout-settings";
import { AuthenticatorSettings } from "../auth/authenticator";
import { Button } from "../../components/ui/button";
import {
  ErrorState,
  Field,
  Loading,
  NextPageError,
  Notice,
  PageHeading,
} from "../../components/common";
import { profileQuery, userRolesQuery } from "../../lib/queries";
import { Preferences } from "../../components/preferences";
import { saveUiPreferences } from "../../lib/ui-preferences-api";
import { canRetryNextPage } from "../../lib/paged-read";
import { requireOnline, useOnline } from "../../lib/online";
import {
  mergeNotificationPages,
  type NotificationItem,
  notificationInboxQuery,
  notificationKeys,
  type NotificationPreferences,
  notificationPreferencesQuery,
  notificationPreferencesSchema,
  refreshNotifications,
  saveNotificationPreferences,
} from "./api";
import "./i18n";
import "./notifications.css";
import { ChannelPreferencesSettings } from "./channel-preferences-settings";
import { DeliverySettings } from "./delivery-settings";
import { QuietHoursSettings } from "./attention-settings";
import "./attention-i18n";
import { CategorySelector, NotificationRow } from "./notification-common";
import { useReadState } from "./use-notification-read-state";

const GlobalChatRetentionSettings = lazy(() =>
  import("../chat/retention").then(({ GlobalChatRetentionSettings }) => ({
    default: GlobalChatRetentionSettings,
  })),
);

type DateGroupKey = "today" | "yesterday" | "older";

/** Compute YYYY-MM-DD in the given time zone for date grouping without DST drift. */
function dayKey(date: Date, zone: string) {
  return new Intl.DateTimeFormat("en-CA", {
    timeZone: zone,
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
  }).format(date);
}

/** Group loaded notifications into Today / Yesterday / Earlier buckets in the user's zone. */
function groupByDate(items: readonly NotificationItem[], zone: string) {
  const today = dayKey(new Date(), zone);
  const [y, m, d] = today.split("-").map(Number);
  const yesterday = new Date(Date.UTC(y, m - 1, d - 1))
    .toISOString()
    .slice(0, 10);
  const buckets: Record<DateGroupKey, NotificationItem[]> = {
    today: [],
    yesterday: [],
    older: [],
  };
  for (const item of items) {
    const key = dayKey(new Date(item.created_at), zone);
    if (key === today) buckets.today.push(item);
    else if (key === yesterday) buckets.yesterday.push(item);
    else buckets.older.push(item);
  }
  return (["today", "yesterday", "older"] as const)
    .filter((key) => buckets[key].length > 0)
    .map((key) => ({ key, items: buckets[key] }));
}

/** Load inbox history on demand through cursors and keep filter/read state separate. */
export function NotificationsPage({
  academy,
}: { academy?: "active" | "grace" } = {}) {
  const [category, setCategory] = useState<NotificationCategory>("all");
  const { t } = useTranslation("inbox");
  const { t: attentionText } = useTranslation("attention");
  const actor = useAuth().session!.user.id;
  const client = useQueryClient();
  const online = useOnline();
  const [unreadOnly, setUnreadOnly] = useState(false);
  const [search, setSearch] = useState("");
  const [undoState, setUndoState] = useState<{
    ids: string[];
    isAll: boolean;
    totalBefore: number;
  } | null>(null);
  const [tabVisible, setTabVisible] = useState(
    () =>
      typeof document === "undefined" || document.visibilityState === "visible",
  );
  useEffect(() => {
    if (typeof document === "undefined") return;
    const onVisibility = () =>
      setTabVisible(document.visibilityState === "visible");
    document.addEventListener("visibilitychange", onVisibility);
    return () => document.removeEventListener("visibilitychange", onVisibility);
  }, []);
  const roles = useQuery({ ...userRolesQuery(actor), enabled: !academy });
  const participantOnly = isParticipantOnly(roles.data);
  const readOnly = academy === "grace";
  const showReminderActions = !academy && roles.isSuccess && !participantOnly;
  const sensitive = Boolean(academy) || participantOnly;
  const query = useInfiniteQuery({
    ...notificationInboxQuery(actor, unreadOnly),
    enabled: online || (!academy && roles.isSuccess && !participantOnly),
    refetchOnReconnect: "always",
    staleTime: sensitive ? 0 : undefined,
    refetchOnMount: academy ? "always" : undefined,
    refetchInterval:
      online && tabVisible ? (sensitive ? 10_000 : 30_000) : false,
  });
  const profile = useQuery({ ...profileQuery(actor), enabled: !academy });
  const {
    mutate: markRead,
    isPending: marking,
    isError: markFailed,
  } = useReadState(actor);
  const markItem = useCallback(
    (id: string, read: boolean) => {
      setUndoState(null);
      markRead({ ids: [id], before: null, read });
    },
    [markRead],
  );
  const refresh = useMutation({
    mutationFn: async () => {
      requireOnline();
      return refreshNotifications();
    },
    onSuccess: () =>
      client.invalidateQueries({ queryKey: notificationKeys.all(actor) }),
  });
  const awaitingAcademy = Boolean(
    academy && query.isFetching && !query.isFetchedAfterMount,
  );
  const retryNext = canRetryNextPage(query);
  const inboxFailed = query.isError && !retryNext;
  const first =
    online && !inboxFailed && !awaitingAcademy
      ? query.data?.pages[0]
      : undefined;
  const loadedItems = useMemo(
    () => mergeNotificationPages(query.data?.pages),
    [query.data?.pages],
  );
  const items = useMemo(
    () =>
      online
        ? loadedItems
        : loadedItems.filter(({ kind }) => notificationMayShowOffline(kind)),
    [loadedItems, online],
  );
  const categoryCounts = useMemo(() => categoryUnreadCounts(items), [items]);
  const term = search.trim().toLocaleLowerCase();
  const visibleItems = useMemo(
    () =>
      items.filter((item) => {
        if (category !== "all" && notificationCategory(item.kind) !== category)
          return false;
        if (!term) return true;
        const kindLabel =
          notificationCategory(item.kind) !== "other" ? t(item.kind) : "";
        return [
          item.title,
          item.kind,
          kindLabel,
          item.removal_reason ?? "",
          item.appeal_decision_reason ?? "",
        ].some((value) => value.toLocaleLowerCase().includes(term));
      }),
    [items, category, term, t],
  );
  const canMark =
    category === "all" && !term
      ? Boolean(first?.unread_count)
      : visibleItems.some((item) => !item.read_at);
  const zone = academy
    ? Intl.DateTimeFormat().resolvedOptions().timeZone
    : (profile.data?.time_zone ?? "Europe/Berlin");
  const groups = useMemo(
    () => groupByDate(visibleItems, zone),
    [visibleItems, zone],
  );
  return (
    <>
      <PageHeading title={t("title")} description={t("description")} />
      {first?.quiet_active && (
        <Notice>
          <strong>{attentionText("active")}</strong> ·{" "}
          {attentionText("criticalCount", {
            count: first.attention_count ?? 0,
          })}{" "}
          — {attentionText("help")}
        </Notice>
      )}
      <section className="panel inbox-tools" aria-label={t("readFilter")}>
        {!academy && (
          <div className="notification-category-panel">
            <CategorySelector
              value={category}
              counts={categoryCounts}
              onChange={setCategory}
            />
            <p className="notification-filter-scope">{t("loadedScope")}</p>
          </div>
        )}
        <div className="inbox-toolbar">
          <div className="inbox-read-filter">
            <label htmlFor="inbox-filter">{t("readFilter")}</label>
            <select
              id="inbox-filter"
              value={unreadOnly ? "unread" : "all"}
              onChange={(event) =>
                setUnreadOnly(event.target.value === "unread")
              }
            >
              <option value="all">{t("all")}</option>
              <option value="unread">{t("unread")}</option>
            </select>
            <Field id="inbox-search" label={t("search")}>
              <input
                id="inbox-search"
                type="search"
                className="inbox-search"
                placeholder={t("searchPlaceholder")}
                value={search}
                onChange={(event) => setSearch(event.target.value)}
              />
            </Field>
            {term && (
              <Button
                type="button"
                variant="ghost"
                size="sm"
                onClick={() => setSearch("")}
              >
                {t("clearSearch")}
              </Button>
            )}
            {first && (
              <span role="status">
                {t("count", { count: first.unread_count })}
              </span>
            )}
          </div>
          <div className="inbox-toolbar-actions">
            {!readOnly && (
              <Button
                variant="secondary"
                disabled={!first || !canMark || marking}
                onClick={() => {
                  const isAll = category === "all" && !term;
                  const affectedUnread = (isAll ? items : visibleItems)
                    .filter((item) => !item.read_at)
                    .map((item) => item.id);
                  const totalBefore = first!.unread_count;
                  setUndoState(null);
                  markRead(
                    isAll
                      ? { ids: null, before: first!.as_of, read: true }
                      : {
                          ids: affectedUnread,
                          before: null,
                          read: true,
                        },
                    {
                      onSuccess: () =>
                        setUndoState({
                          ids: affectedUnread,
                          isAll,
                          totalBefore,
                        }),
                    },
                  );
                }}
              >
                {t(
                  category === "all" && !term
                    ? "markAll"
                    : "markCategoryVisible",
                )}
              </Button>
            )}
            {showReminderActions && (
              <>
                <Button
                  variant="secondary"
                  disabled={!online || refresh.isPending}
                  onClick={() => refresh.mutate()}
                >
                  {t("refresh")}
                </Button>
                <Button asChild variant="ghost">
                  <Link to="/settings">{t("preferences")}</Link>
                </Button>
              </>
            )}
          </div>
        </div>
        {showReminderActions && (
          <details className="inbox-reminders">
            <summary>{t("reminderScope")}</summary>
            <p>{t("refreshHelp")}</p>
          </details>
        )}
        {refresh.isSuccess && <Notice>{t("refreshed")}</Notice>}
        {undoState && !markFailed && (
          <Notice>
            <div className="inbox-undo-notice">
              <span>
                {undoState.isAll
                  ? undoState.totalBefore > undoState.ids.length &&
                    undoState.ids.length > 0
                    ? t("markedInboxReadPartial", {
                        count: undoState.ids.length,
                      })
                    : t("markedInboxRead")
                  : t("markedReadCount", { count: undoState.ids.length })}
              </span>
              <div className="inbox-toolbar-actions">
                {undoState.ids.length > 0 && (
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    disabled={!online || marking}
                    onClick={() => {
                      const ids = undoState.ids;
                      setUndoState(null);
                      markRead({ ids, before: null, read: false });
                    }}
                  >
                    {t("undo")}
                  </Button>
                )}
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  onClick={() => setUndoState(null)}
                >
                  {t("dismiss")}
                </Button>
              </div>
            </div>
          </Notice>
        )}
      </section>
      {(markFailed || refresh.isError) && (
        <Notice kind="error">{t("error")}</Notice>
      )}
      {!online && sensitive ? (
        <Notice>{t("offlineInbox")}</Notice>
      ) : query.isPending || awaitingAcademy ? (
        <Loading />
      ) : inboxFailed ? (
        <ErrorState retry={() => void query.refetch()} />
      ) : !items.length ? (
        <div className="empty-state">{t("empty")}</div>
      ) : (
        <section className="panel">
          {visibleItems.length === 0 ? (
            <p>{t(term ? "searchEmpty" : "categoryEmpty")}</p>
          ) : (
            groups.map((group) => (
              <section
                key={group.key}
                className="inbox-date-group"
                aria-labelledby={`inbox-group-${group.key}`}
              >
                <h2
                  id={`inbox-group-${group.key}`}
                  className="inbox-date-heading"
                >
                  {t(`group_${group.key}`)}
                </h2>
                <ul className="inbox-list">
                  {group.items.map((item) => (
                    <NotificationRow
                      key={item.id}
                      item={item}
                      appealActor={academy ? undefined : actor}
                      zone={zone}
                      disabled={!online || marking}
                      readOnly={readOnly}
                      mark={markItem}
                    />
                  ))}
                </ul>
              </section>
            ))
          )}
          {retryNext ? (
            <NextPageError
              retry={() => void query.fetchNextPage({ cancelRefetch: false })}
              disabled={!online || query.isFetching}
            />
          ) : (
            query.hasNextPage && (
              <Button
                variant="secondary"
                disabled={!online || query.isFetching}
                onClick={() =>
                  void query.fetchNextPage({ cancelRefetch: false })
                }
              >
                {t("more")}
              </Button>
            )
          )}
        </section>
      )}
    </>
  );
}

/** Edit personal categories against the loaded version instead of overwriting current server state blindly. */
function PreferencesForm({
  actor,
  initial,
  reload,
}: {
  actor: string;
  initial: NotificationPreferences;
  reload: () => Promise<NotificationPreferences | undefined>;
}) {
  const { t } = useTranslation("inbox");
  const client = useQueryClient();
  const online = useOnline();
  const { register, handleSubmit, reset, formState } =
    useForm<NotificationPreferences>({
      resolver: zodResolver(notificationPreferencesSchema),
      defaultValues: initial,
    });
  const save = useMutation({
    mutationFn: async (values: NotificationPreferences) => {
      requireOnline();
      return saveNotificationPreferences(values);
    },
    onSuccess: (data) => {
      client.setQueryData(notificationKeys.preferences(actor), data);
      reset(data);
    },
  });
  const recovery = usePreferenceReload(reload, reset, save.reset);
  const pending = save.isPending || recovery.isPending;
  return (
    <form
      className="panel notification-preferences"
      onSubmit={handleSubmit((values) => {
        if (online && !pending) save.mutate(values);
      })}
    >
      <input type="hidden" {...register("version", { valueAsNumber: true })} />
      <fieldset disabled={pending}>
        <legend>{t("title")}</legend>
        {(
          [
            "chat",
            "forum",
            "job_updates",
            "events",
            "invoices",
            "reminders",
          ] as const
        )
          .filter((key) => formState.defaultValues?.[key] !== undefined)
          .map((key) => (
            <label key={key} className="notification-preference">
              <input type="checkbox" {...register(key)} />
              <span>{t(key)}</span>
            </label>
          ))}
      </fieldset>
      <p>{t("preferenceHelp")}</p>
      <PreferenceSaveControls
        namespace="inbox"
        online={online}
        dirty={formState.isDirty}
        save={save}
        reload={recovery}
      />
    </form>
  );
}

/** Load the actor's versioned notification preferences and handle errors before opening the editor. */
export function SettingsPage() {
  const { t, i18n } = useTranslation("inbox");
  const de = i18n.language.startsWith("de");
  const actor = useAuth().session!.user.id;
  const [deliveryOpened, setDeliveryOpened] = useState(false);
  const roles = useQuery(userRolesQuery(actor));
  const guestOnly = isGuestOnly(roles.data);
  const operational = !roles.isPending && !roles.isError && !guestOnly;
  const preferences = useQuery({
    ...notificationPreferencesQuery(actor),
    enabled: operational,
  });
  const preferenceData = usePreferenceEditorData(preferences);
  if (roles.isPending) return <Loading />;
  if (roles.isError) return <ErrorState retry={() => void roles.refetch()} />;
  if (guestOnly)
    return (
      <>
        <PageHeading title={t("settings")} />
        <section className="panel settings-section">
          <h2>{de ? "Darstellung & Sprache" : "Appearance & language"}</h2>
          <Preferences onSave={saveUiPreferences} labeled />
        </section>
        <section className="panel settings-section">
          <h2>{de ? "Mein Konto" : "My account"}</h2>
          <Link className="text-link" to="/profile">
            {de ? "Profil bearbeiten" : "Edit profile"}
          </Link>
        </section>
      </>
    );

  return (
    <>
      <PageHeading title={t("settings")} description={t("settingsHelp")} />
      <section className="panel settings-section section-stack">
        <h2>{de ? "Darstellung & Sprache" : "Appearance & language"}</h2>
        <Preferences onSave={saveUiPreferences} labeled />
        <DashboardCustomization key={actor} actor={actor} />
      </section>
      <section className="panel settings-section">
        <h2>{de ? "Mein Konto" : "My account"}</h2>
        <p>
          {de
            ? "Profil, Passwort und persönliche Kontaktdaten verwalten."
            : "Manage your profile, password and personal contact details."}
        </p>
        <Link className="text-link" to="/profile">
          {de ? "Profil bearbeiten" : "Edit profile"}
        </Link>
      </section>
      {roles.data?.includes("admin") && (
        <>
          <AuthenticatorSettings actor={actor} />
          <Suspense fallback={null}>
            <GlobalChatRetentionSettings actor={actor} />
          </Suspense>
        </>
      )}
      <details className="panel settings-section" open>
        <summary>{de ? "Benachrichtigungen" : "Notifications"}</summary>
        <ChannelPreferencesSettings key={actor} actor={actor} />
        {preferences.isPending ? (
          <Loading />
        ) : !preferenceData ? (
          <ErrorState retry={() => void preferences.refetch()} />
        ) : (
          <>
            {preferences.isError && (
              <ErrorState retry={() => void preferences.refetch()} />
            )}
            <PreferencesForm
              key={actor}
              actor={actor}
              initial={preferenceData}
              reload={async () => {
                const result = await preferences.refetch();
                return result.isSuccess ? result.data : undefined;
              }}
            />
          </>
        )}
      </details>
      <details
        className="panel settings-section"
        onToggle={(event) => {
          if (event.target === event.currentTarget && event.currentTarget.open)
            setDeliveryOpened(true);
        }}
      >
        <summary>{t("deliverySettings")}</summary>
        {deliveryOpened && (
          <div className="section-stack notification-delivery-stack">
            <QuietHoursSettings />
            <DeliverySettings actor={actor} />
            <PushSettings key={actor} actor={actor} />
          </div>
        )}
      </details>
    </>
  );
}
