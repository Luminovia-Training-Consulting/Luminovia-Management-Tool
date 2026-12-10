/** Versioned projection of an individual protected chat history page. */
import { z } from "zod";

export const instant = z.iso.datetime({ offset: true });
export const roomLabel = {
  kind: z.enum([
    "dm",
    "general",
    "topic",
    "lecturer_course",
    "participant_course",
  ]),
  title: z.string(),
};
export const textMessage = {
  sender_name: z.string(),
  body: z.string(),
  created_at: instant,
  edited_at: instant.nullable(),
};
export const chatTranscript = z.strictObject({
  format: z.literal("luminovia.chat.history"),
  version: z.literal(1),
  exported_at: instant,
  room: z.strictObject(roomLabel),
  has_older_messages: z.boolean(),
  next_before_at: instant.nullable(),
  next_before_id: z.uuid().nullable(),
  messages: z.array(z.strictObject(textMessage)).max(500),
});
