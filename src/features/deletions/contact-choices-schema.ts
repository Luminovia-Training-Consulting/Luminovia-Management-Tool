/** The supplementary contact directory returns names and opaque IDs only. */
import { z } from "zod";

export const contactChoice = z.object({ id: z.uuid(), name: z.string() });
export const deletionContactChoicesSchema = z.object({
  items: z.array(contactChoice).max(100),
  next_cursor: z.uuid().nullable(),
});
