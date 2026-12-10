/** Describe the room-scoped archive RPCs separately from live message posting. */
import { z } from "zod";
import {
  archiveDeleted,
  archiveList,
  archivePage,
  archiveReceipt,
  chatArchive,
  importedArchive,
} from "../chat/transfer-archive-schema.ts";

const uuid = { type: "string", format: "uuid" };
const roomId = {
  ...uuid,
  description:
    "Current room ID. Current membership and course chat protection apply to every operation.",
};
const archiveId = {
  ...uuid,
  description: "One of the caller's saved archives in the selected room.",
};
const unavailable =
  "The room or archive is unavailable to the current account, or course chat transfers are protected (42501 or PT403).";
const transferLimit =
  "More than 2,000 messages or the 8 MiB data limit (54000). Use the existing history-page export for longer histories.";

export const chatArchiveOperationDocumentation = {
  export_chat_archive: {
    summary: "Export a complete visible chat archive",
    description:
      "Exports the retained messages currently visible to this room member, including source display names and timestamps, reply references, reaction counts and available attachment metadata. The archive has a proof bound to this installation, room and account. Larger complete histories fail explicitly. Attachments remain subject to the original chat's access rules.",
    parameters: { p_room_id: roomId },
    result: z.toJSONSchema(chatArchive),
    errors: { "403": unavailable, "500": transferLimit },
  },
  import_chat_archive: {
    summary: "Preview or save a private read-only chat archive",
    description:
      "Use false to validate and preview a file from this room. True saves the reviewed file to the caller's private archive. Retry the same apply with identical input and the original request ID. Older history pages can be saved when their source messages uniquely match the current visible history. The caller remains subject to current room access, retention, visibility and deletions. Import creates no live messages or notifications.",
    parameters: {
      p_room_id: roomId,
      p_request_id: {
        ...uuid,
        description:
          "Caller-generated UUID for the exact archive input. Preserve it between preview, apply and any retry.",
      },
      p_archive: z.toJSONSchema(importedArchive),
      p_apply: { type: "boolean", default: false },
    },
    result: z.toJSONSchema(archiveReceipt),
    errors: {
      "400":
        "The file format, request UUID or room kind is incompatible (22023).",
      "403": unavailable,
      "409":
        "The proof, original access or held request identity does not match the reviewed input (PT409).",
      "429":
        "The private archive quota was reached (PT429). An account may store 5 copies per room, 20 total and 32 MiB total.",
      "500": transferLimit,
    },
  },
  list_chat_archives: {
    summary: "List the caller's private archives for a chat",
    description:
      "Lists only the caller's stored copies for the currently accessible room. Message counts follow current visibility and retention.",
    parameters: { p_room_id: roomId },
    result: z.toJSONSchema(archiveList),
    errors: { "403": unavailable },
  },
  read_chat_archive: {
    summary: "Read a private saved chat archive page",
    description:
      "Reads up to 100 visible source messages from one caller-owned archive. A newer page is returned when the cursor is null. Use the returned next_before_position for the next older page. Source deletions, retention and current access continue to limit visibility. Attachment metadata grants no access to the file.",
    parameters: {
      p_room_id: roomId,
      p_archive_id: archiveId,
      p_before_position: {
        type: ["integer", "null"],
        minimum: 1,
        maximum: 2000,
        default: null,
      },
    },
    result: z.toJSONSchema(archivePage),
    errors: {
      "400": "The position cursor is invalid (22023).",
      "403": unavailable,
    },
  },
  delete_chat_archive: {
    summary: "Remove the caller's private archive copy",
    description:
      "Deletes only the caller's saved copy from this room. Live messages, other members' copies and their chat state are unchanged. Repeating the operation returns deleted:false when the copy is already absent.",
    parameters: { p_room_id: roomId, p_archive_id: archiveId },
    result: z.toJSONSchema(archiveDeleted),
    errors: { "403": unavailable },
  },
};
