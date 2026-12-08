import { z } from "zod";

const instant = z.iso.datetime({ offset: true });

export const courseQuestionPage = z.object({
  can_answer: z.boolean(),
  items: z
    .array(
      z.object({
        id: z.uuid(),
        created_at: instant,
        body: z.string().min(1).max(2000),
        answer: z.string().max(4000),
        version: z.number().int().positive(),
      }),
    )
    .max(50),
  next_cursor: z.object({ at: instant, id: z.uuid() }).nullable(),
});
