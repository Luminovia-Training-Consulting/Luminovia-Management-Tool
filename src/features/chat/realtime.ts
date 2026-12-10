/**
 * Lifetime-scoped subscription for one actor and room. Events batch authorized refetches;
 * observed membership revocation immediately discards room data and stops pending refreshes.
 */
import { useCallback, useEffect, useRef, useState } from "react";
import { useQueryClient, type QueryKey } from "@tanstack/react-query";
import { db } from "../../lib/supabase";
import { chatHistoryPageSize, chatKeys, refreshChatHistoryHead } from "./api";

/**
 * Message events carry only message and room IDs. Authorized RPCs remain the
 * source of history; batch refreshes and dispose the room subscription on changes.
 */
export function useChatRealtime(actor: string, room: string | undefined) {
  const client = useQueryClient();
  const [status, setStatus] = useState<"connecting" | "connected" | "retrying">(
    "connecting",
  );
  const statusRef = useRef(status);
  const [revoked, setRevoked] = useState(false);
  const insertQueue = useRef<{
    actor: string;
    room: string;
    request: (id?: string) => void;
  }>(null);
  const refreshAfterSend = useCallback(
    (id: string) => {
      const queue = insertQueue.current;
      if (queue?.actor === actor && queue.room === room) queue.request(id);
    },
    [actor, room],
  );
  useEffect(() => {
    if (!room) return;
    const roomId = room;
    let active = true;
    let accessRevoked = false;
    let visibilityKey: string | undefined;
    let connected = false;
    // Keep history and the room directory independent. Otherwise a long history
    // refresh would delay unread counts, and new events would keep cancelling it.
    function refreshQueue(queryKey: QueryKey, allowLeadingPage = false) {
      let timer: ReturnType<typeof setTimeout> | undefined;
      let queued: "full" | Set<string> | undefined;
      let headRequest: AbortController | undefined;
      let inFlight = false;

      async function revalidate(
        mode: "full" | Set<string>,
        alreadyFetching: boolean,
      ) {
        if (allowLeadingPage && mode !== "full" && !alreadyFetching) {
          const controller = new AbortController();
          headRequest = controller;
          try {
            if (
              await refreshChatHistoryHead(
                client,
                actor,
                roomId,
                mode,
                controller.signal,
              )
            )
              return;
          } catch {
            // A failed leading read leaves the transcript untouched. The regular
            // request confirms access and records authoritative errors.
          } finally {
            headRequest = undefined;
          }
          if (controller.signal.aborted || !active || accessRevoked) return;
        }
        await client.invalidateQueries({ queryKey }, { cancelRefetch: false });
      }
      const schedule = () => {
        if (
          !active ||
          accessRevoked ||
          !queued ||
          inFlight ||
          timer !== undefined
        )
          return;
        timer = setTimeout(() => {
          timer = undefined;
          if (!active || accessRevoked || !queued) return;
          const mode = queued;
          queued = undefined;
          inFlight = true;
          // A page load or a poll that started before this event can finish first.
          // Revalidate once more afterward so its result cannot swallow the event.
          const alreadyFetching =
            client.isFetching({ queryKey, type: "active" }) > 0;
          void revalidate(mode, alreadyFetching).then(() => {
            inFlight = false;
            if (alreadyFetching) queued = "full";
            schedule();
          });
        }, 150);
      };
      return {
        request(inserted?: string) {
          if (!inserted) {
            queued = "full";
            headRequest?.abort();
          } else if (queued !== "full") {
            const insertedIds = queued ?? new Set<string>();
            insertedIds.add(inserted);
            queued =
              insertedIds.size > chatHistoryPageSize ? "full" : insertedIds;
          }
          schedule();
        },
        cancel() {
          if (timer !== undefined) clearTimeout(timer);
          timer = undefined;
          queued = undefined;
          headRequest?.abort();
        },
      };
    }
    const history = refreshQueue(chatKeys.messages(actor, room), true);
    const directory = refreshQueue(chatKeys.rooms(actor));
    const inserted = (id?: string) => {
      history.request(id);
      directory.request();
    };
    // Locally confirmed IDs and Realtime inserts share the same bounded queue.
    insertQueue.current = { actor, room, request: inserted };
    const cancelRefresh = () => {
      history.cancel();
      directory.cancel();
    };
    // The first notification sets a short, fixed deadline. Later events share
    // that refresh, so a busy stream neither restarts every history-page request
    // nor postpones authorised revalidation indefinitely.
    const refresh = (messages: boolean, rooms: boolean) => {
      if (messages) history.request();
      if (rooms) directory.request();
    };
    const channel = db()
      .channel(`portal-room-${room}-${actor}`, {
        config: { postgres_changes_options: { wait: true, timeout: 15000 } },
      })
      .on(
        "postgres_changes",
        {
          event: "INSERT",
          schema: "public",
          table: "messages",
          filter: `room_id=eq.${room}`,
        },
        ({ new: row }) =>
          inserted(typeof row.id === "string" ? row.id : undefined),
      )
      .on(
        "postgres_changes",
        {
          event: "UPDATE",
          schema: "public",
          table: "messages",
          filter: `room_id=eq.${room}`,
        },
        () => refresh(true, false),
      )
      .on(
        "postgres_changes",
        {
          event: "UPDATE",
          schema: "public",
          table: "chat_members",
          filter: `user_id=eq.${actor}`,
        },
        (payload) => {
          if (!active) return;
          // Only this actor's own membership row is visible. Drop removed-room data
          // before revalidating the room list; never place realtime bodies in cache.
          if (payload.new.room_id === room && payload.new.removed_at) {
            accessRevoked = true;
            cancelRefresh();
            setRevoked(true);
            client.removeQueries({ queryKey: chatKeys.messages(actor, room) });
            client.removeQueries({ queryKey: chatKeys.members(actor, room) });
            client.removeQueries({ queryKey: chatKeys.draft(actor, room) });
            void client.invalidateQueries({ queryKey: chatKeys.rooms(actor) });
            return;
          }
          if (payload.new.room_id !== room) {
            refresh(false, true);
            return;
          }
          // A read/mute/pin change needs the directory only. First and incomplete
          // events still refresh history because they cannot prove visibility is unchanged.
          const {
            hidden_generation: generation,
            joined_at: joined,
            removed_at: removed,
          } = payload.new;
          const nextVisibility =
            (typeof generation === "string" ||
              typeof generation === "number") &&
            typeof joined === "string" &&
            removed === null
              ? JSON.stringify([joined, generation])
              : undefined;
          const revalidateHistory =
            nextVisibility === undefined || nextVisibility !== visibilityKey;
          visibilityKey = nextVisibility;
          refresh(revalidateHistory, true);
        },
      )
      .subscribe((next) => {
        if (!active) return;
        const value = next === "SUBSCRIBED" ? "connected" : "retrying";
        // A message or a membership change can commit after the initial RPC
        // starts and before Realtime acknowledges this subscription.
        if (value === "connected" && !connected) refresh(true, true);
        connected = value === "connected";
        if (!connected) visibilityKey = undefined;
        if (value !== statusRef.current) {
          statusRef.current = value;
          setStatus(value);
        }
      });
    return () => {
      active = false;
      insertQueue.current = null;
      cancelRefresh();
      void db().removeChannel(channel);
    };
  }, [actor, room, client]);
  return { status, revoked, refreshAfterSend };
}
