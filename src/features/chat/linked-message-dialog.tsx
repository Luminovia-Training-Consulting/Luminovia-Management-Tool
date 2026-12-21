/** Focus and fetch the exact historical message without changing the open transcript. */
import { useEffect } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { useOnline } from "../../lib/online";
import { Dialog } from "../../components/ui/dialog";
import { ErrorState, Loading, Notice } from "../../components/common";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { chatHistoryContextQuery } from "./api";
import { MessageBubble } from "./message";

/** Keep historical content scoped to the current account and recheck while open. */
export function LinkedMessageDialog({
  actor,
  room,
  messageId,
  zone,
  onClose,
  onAvailable,
  realtimeConnected = false,
}: {
  actor: string;
  room: string;
  messageId: string;
  zone: string;
  onClose: () => void;
  onAvailable: (messageId: string) => void;
  realtimeConnected?: boolean;
}) {
  const { t } = useTranslation("chat");
  const online = useOnline();
  const history = useQuery({
    ...chatHistoryContextQuery(actor, room, messageId, realtimeConnected),
    enabled: online,
  });
  // A link is resolved only after a fresh authorized read. It never advances
  // the timeline cursor while its read-only dialog is open.
  useEffect(() => {
    if (
      online &&
      history.isFetchedAfterMount &&
      history.isSuccess &&
      history.data
    )
      onAvailable(messageId);
  }, [
    online,
    history.isFetchedAfterMount,
    history.isSuccess,
    history.data,
    onAvailable,
    messageId,
  ]);
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      title={t("linkedMessageTitle")}
      description={t("linkedMessageDescription")}
    >
      {!online ? (
        <Notice>{t("translation:offline")}</Notice>
      ) : history.isPending || !history.isFetchedAfterMount ? (
        <Loading />
      ) : history.isError && !isDatabasePermissionDenied(history.error) ? (
        <ErrorState retry={() => void history.refetch()} />
      ) : history.isSuccess && history.data?.length ? (
        <ol className="chat-message-list chat-linked-history">
          {history.data.map((message) => (
            <MessageBubble
              key={message.id}
              message={message}
              highlighted={message.id === messageId}
              actor={actor}
              zone={zone}
              online={false}
              editable={false}
              readOnly
            />
          ))}
        </ol>
      ) : (
        <Notice kind="error">{t("linkedMessageUnavailable")}</Notice>
      )}
    </Dialog>
  );
}
