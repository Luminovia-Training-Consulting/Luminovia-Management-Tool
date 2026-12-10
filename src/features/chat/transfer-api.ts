/** Bind each JSON transfer to the actor and native session that initiated it. */
import type { Session } from "@supabase/supabase-js";
import { saveBlob } from "../../lib/blob-download";
import { checkedMutationSession } from "../auth/mutation-session";

type TransferRpc =
  | "export_chat_history"
  | "import_chat_message_drafts"
  | "export_chat_archive"
  | "import_chat_archive"
  | "list_chat_archives"
  | "read_chat_archive"
  | "delete_chat_archive";

export async function transferRpc(
  name: TransferRpc,
  parameters: Record<string, unknown>,
  initial: Session,
  signal: AbortSignal,
) {
  const actor = initial.user.id;
  const { client, session } = await checkedMutationSession(actor, initial);
  signal.throwIfAborted();
  const { data, error } = await client
    .rpc(name, parameters)
    .setHeader("Authorization", `Bearer ${session.access_token}`)
    .abortSignal(signal);
  signal.throwIfAborted();
  await checkedMutationSession(actor, initial);
  signal.throwIfAborted();
  if (error) throw error;
  return data;
}

/** Deliver previously validated JSON as a browser file under a fixed name. */
export function saveChatJson(data: unknown, name: string, compact = false) {
  saveBlob(
    new Blob([JSON.stringify(data, null, compact ? undefined : 2)], {
      type: "application/json",
    }),
    name,
  );
}
