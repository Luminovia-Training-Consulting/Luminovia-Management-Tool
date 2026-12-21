/**
 * Room directory, direct-message creation and active conversation selection. Selection owns
 * thread lifetime; contacts and membership come from authorized server projections.
 */
import { listenOutside } from "../../components/listen-outside";
import { useEffect, useMemo, useRef, useState } from "react";
import { useLocation, useSearchParams } from "react-router-dom";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  Archive,
  ArchiveRestore,
  ArrowDown,
  ArrowUp,
  BellOff,
  ChevronDown,
  GraduationCap,
  MessageCirclePlus,
  MessagesSquare,
  Pin,
  PinOff,
  Plus,
  Search,
  SlidersHorizontal,
  Trash2,
} from "lucide-react";
import { useAuth } from "../auth/auth-context";
import { readPreference, writePreference } from "../../lib/preferences";
import { db } from "../../lib/supabase";
import { readFailure } from "../../lib/database-errors";
import { requireOnline, useOnline } from "../../lib/online";
import {
  permissionsQuery,
  profileQuery,
  userRolesQuery,
} from "../../lib/queries";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import {
  chatDirectoryFiltersQuery,
  chatKeys,
  chatRoomArchivesQuery,
  chatRoomPinsQuery,
  chatRoomsQuery,
  decorateChatRooms,
  type ChatDirectoryFacet,
} from "./api";
import { ContactPicker, CreateGroup, RoomIcon } from "./manage";
import { ChatThread } from "./thread";

import { RoomActivity } from "./room-activity";
import { RoomUnread } from "./room-unread";
import { TopicInvitationInbox } from "./topic-invitations";
import "./room-unread-i18n";
import "./i18n";
import "./pins-i18n";
import "./room-archive-i18n";
import "./chat.css";

const filterCategories = ["company", "staff", "course", "lecturer"] as const;
type DirectoryPreference = {
  category: ChatDirectoryFacet["category"] | "";
  key: string;
  archived: boolean;
  unread: boolean;
};
const defaultDirectory: DirectoryPreference = {
  category: "",
  key: "",
  archived: false,
  unread: false,
};

function readDirectory(actor: string): DirectoryPreference {
  try {
    const saved = JSON.parse(
      readPreference(`chat-directory.${actor}`) ?? "null",
    );
    const category =
      filterCategories.find((value) => value === saved?.category) ?? "";
    return {
      category,
      key: category && typeof saved?.key === "string" ? saved.key : "",
      archived: saved?.archived === true,
      unread: saved?.unread === true,
    };
  } catch {
    return defaultDirectory;
  }
}

/** Select rooms and start DMs using authorized contact/room projections. */
export function ChatPage() {
  const { session } = useAuth();
  const actor = session!.user.id;
  return <ChatDirectory key={actor} actor={actor} />;
}

function ChatDirectory({ actor }: { actor: string }) {
  const { t, i18n } = useTranslation("chat");
  const common = useTranslation().t;
  const online = useOnline();
  const client = useQueryClient();
  const [params, setParams] = useSearchParams();
  const navigationKey = useLocation().key;
  const selectedId = params.get("room");
  const messageId = params.get("message");
  const [realtimeConnected, setRealtimeConnected] = useState(false);
  const rooms = useQuery(chatRoomsQuery(actor, realtimeConnected));
  const pinOptions = chatRoomPinsQuery(actor);
  const archiveOptions = chatRoomArchivesQuery(actor);
  const pins = useQuery(pinOptions);
  const archives = useQuery(archiveOptions);
  // A background denial can leave data in the query cache. Do not mount
  // the previous thread or expose its title while access is revoked.
  const failure = readFailure(rooms.error)?.key;
  const authorizedRooms =
    failure === "readForbidden" || failure === "readSession"
      ? undefined
      : rooms.data;
  const decoratedRooms = useMemo(
    () => decorateChatRooms(authorizedRooms ?? [], pins.data, archives.data),
    [authorizedRooms, pins.data, archives.data],
  );
  // The shell owns the profile request; observe its cached zone without initiating another request.
  const profile = useQuery({ ...profileQuery(actor), enabled: false });
  const permissions = useQuery(permissionsQuery(actor));
  const roles = useQuery(userRolesQuery(actor));
  const [search, setSearch] = useState("");
  const [showFacets, setShowFacets] = useState(false);
  const facetTrigger = useRef<HTMLButtonElement>(null);
  const facetPanel = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!showFacets || !facetPanel.current) return;
    return listenOutside(
      facetPanel.current,
      () => setShowFacets(false),
      facetTrigger.current,
    );
  }, [showFacets]);
  const [showIdleCourseRooms, setShowIdleCourseRooms] = useState(false);
  const [filter, setFilter] = useState(() => readDirectory(actor));
  const category = filter.category;
  const needle = search.trim().toLocaleLowerCase(i18n.language);
  // Scanning all visible rooms for facets is only needed for label search or
  // facet controls. Listing and opening unfiltered rooms use their own query.
  const needsFacets = showFacets || Boolean(category || needle);
  const directoryFilters = useQuery({
    ...chatDirectoryFiltersQuery(actor, realtimeConnected),
    enabled: needsFacets,
  });
  const showArchived = filter.archived;
  function changeFilter(changes: Partial<DirectoryPreference>) {
    const next = { ...filter, ...changes };
    setFilter(next);
    // Historical company facets can contain a name instead of an identifier.
    writePreference(
      `chat-directory.${actor}`,
      JSON.stringify({
        ...next,
        key: next.key.startsWith("job-name:") ? "" : next.key,
      }),
    );
  }
  const archiveText = useTranslation("chatRoomArchive").t;
  const [contactsOpen, setContactsOpen] = useState(false);
  const [groupOpen, setGroupOpen] = useState(false);
  const [clearRoomId, setClearRoomId] = useState<string | null>(null);
  const roomToClear = clearRoomId
    ? decoratedRooms.find(
        (room) => room.id === clearRoomId && !room.personal_deleted,
      )
    : undefined;
  if (clearRoomId && !roomToClear) setClearRoomId(null);
  const [clearTrigger, setClearTrigger] = useState<HTMLButtonElement | null>(
    null,
  );
  const directoryHeading = useRef<HTMLHeadingElement>(null);
  const threadHeading = useRef<HTMLHeadingElement>(null);
  const roomTrigger = useRef<HTMLButtonElement | null>(null);
  const contactNavigation = useRef<symbol | null>(null);
  const loungeNavigation = useRef<symbol | null>(null);
  const restoreDirectoryFocus = useRef(false);
  const [roomSearch, setRoomSearch] = useState<HTMLInputElement | null>(null);
  const previousRooms = useRef(new Set<string>());
  const previousDeleted = useRef(new Set<string>());
  const selected = decoratedRooms.find((room) => room.id === selectedId);
  const canManageCourses =
    permissions.data?.includes("courses.manage") ?? false;
  const canImportDrafts =
    roles.data?.some((role) =>
      ["admin", "management", "client"].includes(role),
    ) ?? false;
  const staff =
    roles.data?.some((role) =>
      ["admin", "management", "lecturer", "senior_lecturer"].includes(role),
    ) ?? false;
  const lecturer =
    roles.data?.some((role) =>
      ["admin", "lecturer", "senior_lecturer"].includes(role),
    ) ?? false;
  const selectRoom = (room: string | null, trigger?: HTMLButtonElement) => {
    contactNavigation.current = null;
    loungeNavigation.current = null;
    const next = new URLSearchParams(params);
    next.delete("contact");
    next.delete("message");
    if (room) {
      next.set("room", room);
      roomTrigger.current = trigger ?? null;
    } else next.delete("room");
    setParams(next);
  };
  function backToRooms() {
    restoreDirectoryFocus.current = true;
    selectRoom(null);
  }
  useEffect(() => {
    if (selectedId) {
      // On mobile the selected button disappears with the directory pane.
      const trigger = roomTrigger.current;
      if (trigger && trigger.getClientRects().length === 0) {
        threadHeading.current?.focus();
      }
    } else if (restoreDirectoryFocus.current) {
      restoreDirectoryFocus.current = false;
      const trigger = roomTrigger.current;
      const target =
        trigger && trigger.getClientRects().length
          ? trigger
          : directoryHeading.current;
      target?.focus();
      roomTrigger.current = null;
    }
  }, [selectedId]);
  useEffect(
    () => () => {
      loungeNavigation.current = null;
    },
    [navigationKey],
  );
  const contact = params.get("contact");
  const { mutate: openContactDm, isError: contactFailed } = useMutation({
    mutationFn: async (userId: string) => {
      requireOnline();
      const { data, error } = await db().rpc("create_dm", {
        p_user_id: userId,
      });
      if (error || !data) throw error ?? new Error("unconfirmed");
      return data as string;
    },
    onSuccess: () =>
      client.invalidateQueries({ queryKey: chatKeys.rooms(actor) }),
  });
  useEffect(() => {
    if (!contact || !/^[0-9a-f-]{36}$/i.test(contact) || !online) return;
    const opening = Symbol();
    contactNavigation.current = opening;
    openContactDm(contact, {
      onSuccess: (id) => {
        // A completed request may refresh the catalogue after leaving its link.
        if (contactNavigation.current === opening)
          setParams({ room: id }, { replace: true });
      },
    });
    return () => {
      contactNavigation.current = null;
    };
  }, [contact, online, openContactDm, setParams]);
  useEffect(() => {
    if (!rooms.data) return;
    const current = new Set(rooms.data.map((room) => room.id));
    for (const id of previousRooms.current) {
      if (current.has(id)) continue;
      client.removeQueries({ queryKey: chatKeys.messages(actor, id) });
      client.removeQueries({ queryKey: chatKeys.members(actor, id) });
      client.removeQueries({ queryKey: chatKeys.draft(actor, id) });
    }
    const deleted = new Set(
      rooms.data.filter((room) => room.personal_deleted).map((room) => room.id),
    );
    for (const id of deleted)
      if (!previousDeleted.current.has(id))
        client.removeQueries({ queryKey: chatKeys.draft(actor, id) });
    previousDeleted.current = deleted;
    previousRooms.current = current;
  }, [rooms.data, actor, client]);
  const general = useMutation({
    mutationFn: async () => {
      requireOnline();
      const { data, error } = await db().rpc("ensure_general_chat");
      if (error || !data) throw error ?? new Error("unconfirmed");
      return data as string;
    },
    onSuccess: () =>
      client.invalidateQueries({ queryKey: chatKeys.rooms(actor) }),
  });
  function openLounge() {
    const opening = Symbol();
    contactNavigation.current = null;
    loungeNavigation.current = opening;
    general.mutate(undefined, {
      onSuccess: (room) => {
        if (loungeNavigation.current === opening) selectRoom(room);
      },
    });
  }
  const refreshPins = () =>
    client.invalidateQueries({ queryKey: pinOptions.queryKey, exact: true });
  const pin = useMutation({
    mutationFn: async ({ room, pinned }: { room: string; pinned: boolean }) => {
      requireOnline();
      const { error } = await db().rpc("set_chat_pin", {
        p_room_id: room,
        p_pinned: pinned,
      });
      if (error) throw error;
    },
    onSuccess: refreshPins,
  });
  const archive = useMutation({
    mutationFn: async ({
      room,
      archived,
    }: {
      room: string;
      archived: boolean;
    }) => {
      requireOnline();
      const { error } = await db().rpc("set_chat_personal_archive", {
        p_room_id: room,
        p_archived: archived,
      });
      if (error) throw error;
    },
    onSuccess: () =>
      client.invalidateQueries({
        queryKey: archiveOptions.queryKey,
        exact: true,
      }),
  });
  const clearRoom = useMutation({
    mutationFn: async (room: string) => {
      requireOnline();
      const { error } = await db().rpc("clear_personal_chat", {
        p_room_id: room,
      });
      if (error) throw error;
    },
    onSuccess: async (_, room) => {
      if (selectedId === room) selectRoom(null);
      client.removeQueries({ queryKey: chatKeys.draft(actor, room) });
      const history = chatKeys.messages(actor, room);
      client.removeQueries({ queryKey: history, type: "inactive" });
      await Promise.all([
        client.invalidateQueries({ queryKey: chatKeys.rooms(actor) }),
        client.invalidateQueries({ queryKey: chatKeys.roomPreferences(actor) }),
        client.invalidateQueries({ queryKey: history }),
        client.invalidateQueries({ queryKey: ["course-chat-messages", actor] }),
        client.invalidateQueries({ queryKey: ["course-chat-rooms", actor] }),
        client.invalidateQueries({ queryKey: ["unified-search", actor] }),
      ]);
      setClearRoomId(null);
    },
  });
  const pinnedOrder = decoratedRooms
    .filter((room) => room.pinned)
    .sort((a, b) => (a.pinOrder ?? 0) - (b.pinOrder ?? 0))
    .map((room) => room.id);
  const movePin = useMutation({
    mutationFn: async ({
      room,
      direction,
    }: {
      room: string;
      direction: "up" | "down";
    }) => {
      requireOnline();
      const { error } = await db().rpc("move_chat_pin", {
        p_room_id: room,
        p_direction: direction,
        p_expected_order: pinnedOrder,
      });
      if (error) throw error;
    },
    onSettled: refreshPins,
  });
  const directoryRooms = useMemo(
    () =>
      decoratedRooms.filter(
        (room) =>
          !room.personal_deleted &&
          Boolean(room.personal_archived) === showArchived,
      ),
    [decoratedRooms, showArchived],
  );
  const key = category ? filter.key : "";
  const facetRows =
    needsFacets && directoryFilters.isSuccess
      ? directoryFilters.data
      : undefined;
  const waitingForFacets = Boolean(
    (category || needle) && directoryFilters.isPending,
  );
  const incompleteSearch = Boolean(needle && directoryFilters.isError);
  const failedFacets = Boolean(category && directoryFilters.isError);
  const { facetsByRoom, options } = useMemo(() => {
    const directoryIds = new Set(directoryRooms.map(({ id }) => id));
    const facetsByRoom = new Map<string, ChatDirectoryFacet[]>();
    const options = new Map<string, string>();
    for (const facet of facetRows ?? []) {
      if (!directoryIds.has(facet.room_id)) continue;
      const facets = facetsByRoom.get(facet.room_id) ?? [];
      facets.push(facet);
      facetsByRoom.set(facet.room_id, facets);
      if (facet.category === category)
        options.set(facet.facet_key, facet.label);
    }
    return { facetsByRoom, options };
  }, [category, directoryRooms, facetRows]);
  const missingFacet = Boolean(key && !options.has(key));
  const filtered = directoryRooms
    .filter((room) => {
      const facets = facetsByRoom.get(room.id) ?? [];
      const title = room.kind === "general" ? t("kind_general") : room.title;
      return (
        (!filter.unread || room.unread_count > 0 || room.manual_unread) &&
        (!category ||
          facets.some(
            (facet) =>
              facet.category === category && (!key || facet.facet_key === key),
          )) &&
        (!needle ||
          [title, ...facets.map(({ label }) => label)].some((label) =>
            label.toLocaleLowerCase(i18n.language).includes(needle),
          ))
      );
    })
    .sort(
      (a, b) =>
        Number(Boolean(b.pinned)) - Number(Boolean(a.pinned)) ||
        (a.pinned && b.pinned ? (a.pinOrder ?? 0) - (b.pinOrder ?? 0) : 0),
    );
  const hasFilter = Boolean(needle || category || filter.unread);
  const idleCourseRooms = new Set(
    !hasFilter && !showArchived
      ? filtered
          .filter(
            (room) =>
              (room.kind === "lecturer_course" ||
                room.kind === "participant_course") &&
              room.id !== selectedId &&
              !room.pinned &&
              !room.last_message_at &&
              !room.manual_unread &&
              !room.unread_count,
          )
          .map(({ id }) => id)
      : [],
  );
  const visibleRooms = showIdleCourseRooms
    ? filtered
    : filtered.filter(({ id }) => !idleCourseRooms.has(id));
  return (
    <section
      className={`chat-page ${selectedId ? "chat-page-has-selection" : ""}`}
    >
      {contact && contactFailed && <Notice kind="error">{t("error")}</Notice>}
      <header className="chat-page-heading">
        <h1>{t("title")}</h1>
        <div className="chat-page-actions">
          <Button
            variant="secondary"
            onClick={() => setContactsOpen(true)}
            disabled={!online}
          >
            <MessageCirclePlus size={17} aria-hidden="true" />
            {t("newMessage")}
          </Button>
          {staff && (
            <Button onClick={() => setGroupOpen(true)} disabled={!online}>
              <Plus size={17} aria-hidden="true" />
              {t("newGroup")}
            </Button>
          )}
        </div>
      </header>
      <div
        className={`chat-workspace ${selectedId ? "chat-has-selection" : ""}`}
      >
        <aside className="chat-directory" aria-label={t("rooms")}>
          <div className="chat-directory-tools">
            <div className="chat-directory-heading">
              <h2 ref={directoryHeading} tabIndex={-1}>
                {t("rooms")}
              </h2>
              <span className="badge" aria-live="polite">
                {visibleRooms.length}
              </span>
            </div>
            <div className="chat-directory-search-row">
              <div className="chat-room-search">
                <Search size={16} aria-hidden="true" />
                <label className="sr-only" htmlFor="chat-room-search">
                  {t("searchRooms")}
                </label>
                <input
                  id="chat-room-search"
                  ref={setRoomSearch}
                  type="search"
                  value={search}
                  onChange={(event) => setSearch(event.target.value)}
                  placeholder={t("searchRoomsHint")}
                />
              </div>
              <Button
                ref={facetTrigger}
                type="button"
                variant="ghost"
                className="chat-facet-toggle"
                aria-label={t(category ? "filtersActive" : "filters")}
                aria-expanded={showFacets}
                aria-controls="chat-directory-filters"
                onClick={() => setShowFacets((open) => !open)}
              >
                <SlidersHorizontal size={17} aria-hidden="true" />
                {t("filters")}
                {category && (
                  <span className="chat-facet-dot" aria-hidden="true" />
                )}
              </Button>
            </div>
            <div
              ref={facetPanel}
              id="chat-directory-filters"
              className="chat-directory-filters"
              hidden={!showFacets}
              onKeyDown={(event) => {
                if (event.key !== "Escape" || event.defaultPrevented) return;
                event.preventDefault();
                event.stopPropagation();
                setShowFacets(false);
                facetTrigger.current?.focus();
              }}
            >
              <Field id="chat-directory-category" label={t("filterCategory")}>
                <select
                  value={category}
                  disabled={!directoryFilters.isSuccess}
                  onChange={(event) => {
                    const category =
                      filterCategories.find(
                        (item) => item === event.target.value,
                      ) ?? "";
                    changeFilter({ category, key: "" });
                  }}
                >
                  <option value="">{t("filterAll")}</option>
                  {filterCategories.map((item) => (
                    <option key={item} value={item}>
                      {t(`filter_${item}`)}
                    </option>
                  ))}
                </select>
              </Field>
              {category &&
                directoryFilters.isSuccess &&
                (options.size > 0 || key) && (
                  <Field
                    id="chat-directory-value"
                    label={t(`filterValue_${category}`)}
                  >
                    <select
                      value={missingFacet ? "unavailable" : key}
                      onChange={(event) =>
                        changeFilter({ key: event.target.value })
                      }
                    >
                      <option value="">{t("filterAllMatches")}</option>
                      {missingFacet && (
                        <option value="unavailable" disabled>
                          {t("unavailableFilterValue")}
                        </option>
                      )}
                      {[...options]
                        .sort(([, a], [, b]) =>
                          a.localeCompare(b, i18n.language),
                        )
                        .map(([value, label]) => (
                          <option key={value} value={value}>
                            {label}
                          </option>
                        ))}
                    </select>
                  </Field>
                )}
              {directoryFilters.isPending && !waitingForFacets && (
                <p role="status">{common("loading")}</p>
              )}
              {directoryFilters.isError &&
                !failedFacets &&
                !incompleteSearch && (
                  <Button
                    size="sm"
                    variant="secondary"
                    onClick={() => void directoryFilters.refetch()}
                  >
                    {t("retryFilters")}
                  </Button>
                )}
            </div>
            <div
              className="chat-room-tabs"
              role="group"
              aria-label={archiveText("filter")}
            >
              <Button
                type="button"
                variant="ghost"
                aria-pressed={!showArchived}
                onClick={() => changeFilter({ archived: false })}
              >
                {archiveText("active")}
              </Button>
              <Button
                type="button"
                variant="ghost"
                aria-pressed={showArchived}
                onClick={() => changeFilter({ archived: !showArchived })}
              >
                {archiveText("archived")}
              </Button>
              <Button
                type="button"
                variant="ghost"
                aria-pressed={filter.unread}
                onClick={() => changeFilter({ unread: !filter.unread })}
              >
                {t("filterUnread")}
              </Button>
            </div>
          </div>
          <div className="chat-directory-results">
            {idleCourseRooms.size > 0 && (
              <Button
                type="button"
                variant="ghost"
                className="chat-course-room-toggle"
                aria-expanded={showIdleCourseRooms}
                onClick={() => setShowIdleCourseRooms((open) => !open)}
              >
                <GraduationCap size={17} aria-hidden="true" />
                <span>{t("idleCourseRooms")}</span>
                <span className="badge">{idleCourseRooms.size}</span>
                <ChevronDown size={15} aria-hidden="true" />
              </Button>
            )}
            {lecturer && !hasFilter && !showArchived && (
              <button
                className="chat-lounge"
                type="button"
                onClick={openLounge}
                disabled={!online || general.isPending}
              >
                <span aria-hidden="true">✳</span>
                <span>{t("lecturerLounge")}</span>
              </button>
            )}
            {general.isError && (
              <Notice kind="error">{t("actionError")}</Notice>
            )}
            {staff && (
              <TopicInvitationInbox actor={actor} onRoom={selectRoom} />
            )}
            {archive.isError && (
              <Notice kind="error">{archiveText("failed")}</Notice>
            )}
            {(pin.isError || movePin.isError) && (
              <Notice kind="error">{t("pinError")}</Notice>
            )}
            {incompleteSearch && !failedFacets && (
              <div className="chat-list-empty">
                <Notice kind="error">{t("roomLabelSearchUnavailable")}</Notice>
                <Button
                  variant="secondary"
                  onClick={() => void directoryFilters.refetch()}
                >
                  {t("retryFilters")}
                </Button>
              </div>
            )}
            {archives.isError && archives.data && (
              <ErrorState
                error={archives.error}
                retry={() => void archives.refetch()}
              />
            )}
            {pins.isError && (
              <div className="chat-list-empty">
                <Notice kind="error">{t("pinLoadError")}</Notice>
                <Button
                  variant="secondary"
                  disabled={!online}
                  onClick={() => void pins.refetch()}
                >
                  {common("retry")}
                </Button>
              </div>
            )}
            {rooms.isPending || archives.isPending ? (
              <Loading />
            ) : rooms.isError || (archives.isError && !archives.data) ? (
              <ErrorState
                error={rooms.error ?? archives.error}
                retry={() => {
                  if (rooms.isError) void rooms.refetch();
                  if (archives.isError) void archives.refetch();
                }}
              />
            ) : waitingForFacets ? (
              <Loading />
            ) : failedFacets ? (
              <div className="chat-list-empty">
                <ErrorState retry={() => void directoryFilters.refetch()} />
                <Button
                  variant="secondary"
                  onClick={() => changeFilter({ category: "", key: "" })}
                >
                  {t("clearFilters")}
                </Button>
              </div>
            ) : visibleRooms.length ? (
              <ul className="chat-room-list">
                {visibleRooms.map((room) => (
                  <li key={room.id} className="chat-room-row">
                    <button
                      type="button"
                      className={`chat-room-button ${room.id === selectedId ? "is-selected" : ""}`}
                      aria-pressed={room.id === selectedId}
                      onClick={(event) =>
                        selectRoom(room.id, event.currentTarget)
                      }
                    >
                      <span
                        className={`chat-room-symbol chat-kind-${room.kind}`}
                        aria-hidden="true"
                      >
                        <RoomIcon kind={room.kind} />
                      </span>
                      <span className="chat-room-copy">
                        <strong>
                          {room.kind === "general"
                            ? t("kind_general")
                            : room.title || t(`kind_${room.kind}`)}
                        </strong>
                        <small>{t(`kind_${room.kind}`)}</small>
                        {room.last_message_preview && (
                          <small
                            className="chat-room-preview"
                            title={room.last_message_preview}
                          >
                            <span className="sr-only">
                              {t("lastMessagePreview")}:
                            </span>
                            {room.last_message_preview}
                          </small>
                        )}
                        <RoomActivity
                          instant={room.last_message_at}
                          zone={profile.data?.time_zone}
                        />
                      </span>
                      <span className="chat-room-indicators">
                        {room.unread_count > 0 && (
                          <span
                            className="chat-unread"
                            aria-label={t("unread", {
                              count: Number(room.unread_count),
                            })}
                          >
                            {room.unread_count}
                          </span>
                        )}
                        {room.manual_unread && (
                          <span
                            className="chat-unread"
                            aria-label={i18n.t("marked", {
                              ns: "chatRoomUnread",
                            })}
                            title={i18n.t("marked", { ns: "chatRoomUnread" })}
                          >
                            ●
                          </span>
                        )}
                        {room.muted && (
                          <BellOff size={13} aria-label={t("muted")} />
                        )}
                      </span>
                    </button>
                    {(room.kind === "dm" || room.kind === "topic") && (
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon"
                        aria-label={archiveText(
                          room.personal_archived ? "restore" : "archive",
                          { title: room.title },
                        )}
                        title={
                          room.id === selectedId && !room.personal_archived
                            ? archiveText("closeFirst")
                            : archiveText(
                                room.personal_archived ? "restore" : "archive",
                                { title: room.title },
                              )
                        }
                        disabled={
                          !online ||
                          !archives.isSuccess ||
                          archive.isPending ||
                          (room.id === selectedId && !room.personal_archived)
                        }
                        onClick={() =>
                          archive.mutate({
                            room: room.id,
                            archived: !room.personal_archived,
                          })
                        }
                      >
                        {room.personal_archived ? (
                          <ArchiveRestore size={16} />
                        ) : (
                          <Archive size={16} />
                        )}
                      </Button>
                    )}
                    <RoomUnread
                      actor={actor}
                      room={room}
                      selected={room.id === selectedId}
                    />
                    <Button
                      variant="ghost"
                      size="icon"
                      aria-label={t(room.pinned ? "unpinRoom" : "pinRoom", {
                        title: room.title || t(`kind_${room.kind}`),
                      })}
                      aria-pressed={Boolean(room.pinned)}
                      disabled={
                        !online ||
                        !pins.isSuccess ||
                        pin.isPending ||
                        movePin.isPending
                      }
                      onClick={() =>
                        pin.mutate({ room: room.id, pinned: !room.pinned })
                      }
                    >
                      {room.pinned ? <PinOff size={16} /> : <Pin size={16} />}
                    </Button>
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon"
                      aria-label={t("clearRoomLabel", {
                        title: room.title || t(`kind_${room.kind}`),
                      })}
                      title={t("clearRoom")}
                      disabled={!online || clearRoom.isPending}
                      onClick={(event) => {
                        setClearTrigger(event.currentTarget);
                        clearRoom.reset();
                        setClearRoomId(room.id);
                      }}
                    >
                      <Trash2 size={16} aria-hidden="true" />
                    </Button>
                    {room.pinned && (
                      <div className="chat-pin-reorder">
                        {(["up", "down"] as const).map((direction) => (
                          <Button
                            key={direction}
                            variant="ghost"
                            size="icon"
                            aria-label={t(
                              direction === "up" ? "movePinUp" : "movePinDown",
                              { title: room.title || t(`kind_${room.kind}`) },
                            )}
                            disabled={
                              !online ||
                              !pins.isSuccess ||
                              pin.isPending ||
                              movePin.isPending ||
                              !filtered.some(
                                (item) =>
                                  item.id ===
                                  pinnedOrder[
                                    pinnedOrder.indexOf(room.id) +
                                      (direction === "up" ? -1 : 1)
                                  ],
                              ) ||
                              (direction === "up"
                                ? pinnedOrder[0] === room.id
                                : pinnedOrder.at(-1) === room.id)
                            }
                            onClick={() =>
                              movePin.mutate({ room: room.id, direction })
                            }
                          >
                            {direction === "up" ? (
                              <ArrowUp size={14} />
                            ) : (
                              <ArrowDown size={14} />
                            )}
                          </Button>
                        ))}
                      </div>
                    )}
                  </li>
                ))}
              </ul>
            ) : idleCourseRooms.size === 0 ? (
              <div className="chat-list-empty">
                <MessagesSquare size={28} />
                {hasFilter ? (
                  <>
                    <h3>{t("noFilterMatches")}</h3>
                    <Button
                      variant="secondary"
                      onClick={() => {
                        setSearch("");
                        changeFilter({ category: "", key: "", unread: false });
                      }}
                    >
                      {t("clearFilters")}
                    </Button>
                  </>
                ) : (
                  <>
                    <h3>
                      {showArchived ? archiveText("empty") : t("noRooms")}
                    </h3>
                    <p>
                      {showArchived
                        ? archiveText("emptyHint")
                        : t("noRoomsHint")}
                    </p>
                  </>
                )}
              </div>
            ) : null}
          </div>
        </aside>
        <div className="chat-conversation">
          {rooms.isPending ? (
            <Loading />
          ) : selected ? (
            <ChatThread
              key={`${selected.id}:${messageId ?? ""}`}
              actor={actor}
              room={selected}
              canManageCourses={canManageCourses}
              canImportDrafts={canImportDrafts}
              messageId={messageId}
              draft={client.getQueryData(chatKeys.draft(actor, selected.id))}
              onDraftChange={(text, sentText) =>
                client.setQueryData<string>(
                  chatKeys.draft(actor, selected.id),
                  (current) =>
                    sentText !== undefined && current !== sentText
                      ? current
                      : text,
                )
              }
              headingRef={threadHeading}
              onBack={backToRooms}
              onRealtimeStatus={setRealtimeConnected}
            />
          ) : selectedId ? (
            <div className="chat-room-denied">
              <Notice kind="error">{t("roomUnavailable")}</Notice>
              <Button variant="secondary" onClick={backToRooms}>
                {t("rooms")}
              </Button>
            </div>
          ) : (
            <div className="chat-welcome">
              <div className="chat-welcome-motif" aria-hidden="true">
                <MessagesSquare size={46} />
                <span>✳</span>
              </div>
              <h2>{t("chooseRoom")}</h2>
              <p>{t("chooseRoomHint")}</p>
            </div>
          )}
        </div>
      </div>
      <Dialog
        open={Boolean(roomToClear)}
        onOpenChange={(open) => {
          if (!open && !clearRoom.isPending) setClearRoomId(null);
        }}
        title={t("clearRoom")}
        description={t("clearRoomDescription", {
          title:
            roomToClear?.title ||
            (roomToClear ? t(`kind_${roomToClear.kind}`) : ""),
        })}
        closeDisabled={clearRoom.isPending}
        returnFocusTo={clearTrigger?.isConnected ? clearTrigger : roomSearch}
      >
        <div className="form-actions">
          <Button
            variant="secondary"
            onClick={() => setClearRoomId(null)}
            disabled={clearRoom.isPending}
          >
            {common("cancel")}
          </Button>
          <Button
            variant="danger"
            onClick={() => roomToClear && clearRoom.mutate(roomToClear.id)}
            disabled={!online || clearRoom.isPending}
          >
            {t("clearRoom")}
          </Button>
        </div>
        {clearRoom.isError && (
          <Notice kind="error">{t("clearRoomError")}</Notice>
        )}
      </Dialog>
      <ContactPicker
        actor={actor}
        open={contactsOpen}
        onOpenChange={setContactsOpen}
        onRoom={selectRoom}
      />
      {staff && (
        <CreateGroup
          actor={actor}
          canManageCourses={canManageCourses}
          open={groupOpen}
          onOpenChange={setGroupOpen}
          onRoom={selectRoom}
        />
      )}
    </section>
  );
}
