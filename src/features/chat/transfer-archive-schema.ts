/** Strict file and server schemas for room-scoped private archives. */
import { z } from "zod";
import {
  chatTranscript,
  instant,
  roomLabel,
  textMessage,
} from "./transfer-history-schema.ts";

export const maximumArchiveBytes = 8 * 1024 * 1024;
const archiveMessage = z.strictObject({
  id: z.uuid(),
  ...textMessage,
  reply_to_id: z.uuid().nullable(),
  reactions: z.array(
    z.strictObject({ emoji: z.string(), count: z.number().int().positive() }),
  ),
  attachment: z
    .strictObject({
      name: z.string(),
      size_bytes: z.number().int().nonnegative(),
      mime_type: z.string(),
    })
    .nullable(),
});
export const chatArchive = z.strictObject({
  format: z.literal("luminovia.chat.archive"),
  version: z.literal(1),
  exported_at: instant,
  room: z.strictObject({ id: z.uuid(), ...roomLabel }),
  messages: z.array(archiveMessage).max(2000),
  proof: z.string().regex(/^chat-hmac-v[1-9][0-9]{0,5}:[0-9a-f]{64}$/),
});
export const importedArchive = z.discriminatedUnion("format", [
  chatArchive,
  chatTranscript,
]);
export type ImportedArchive = z.infer<typeof importedArchive>;
const source = z.enum(["portal", "legacy"]);
const count = z.number().int().min(0).max(2000);
export const archiveReceipt = z.strictObject({
  archive_id: z.uuid().nullable(),
  applied: z.boolean(),
  duplicate: z.boolean(),
  message_count: count,
  source,
  source_exported_at: instant,
});
export type ArchiveReceipt = z.infer<typeof archiveReceipt>;
const archiveSummary = z.strictObject({
  id: z.uuid(),
  message_count: count,
  source,
  source_exported_at: instant,
  imported_at: instant,
});
export const archiveList = z.strictObject({
  items: z.array(archiveSummary).max(5),
});
export const archivePage = z.strictObject({
  archive: archiveSummary,
  messages: z
    .array(archiveMessage.extend({ position: z.number().int().nonnegative() }))
    .max(100),
  next_before_position: z.number().int().positive().nullable(),
});
export type ArchivePage = z.infer<typeof archivePage>;
export const archiveDeleted = z.strictObject({ deleted: z.boolean() });
