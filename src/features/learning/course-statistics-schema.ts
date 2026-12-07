import { z } from "zod";

const nonnegative = z.number().int().nonnegative();
const marks = {
  present: nonnegative,
  absent: nonnegative,
  excused: nonnegative,
};

export const courseStatisticsSchema = z.strictObject({
  totals: z.strictObject({
    ...marks,
    elapsed_sessions: nonnegative,
    participants: nonnegative,
  }),
  premium: z.boolean(),
  completed: z.boolean(),
  lecturers: z.array(
    z.strictObject({
      id: z.uuid(),
      name: z.string(),
      count: nonnegative,
      average: z.number().min(1).max(5).nullable(),
    }),
  ),
  participants: z
    .array(z.strictObject({ user_id: z.uuid(), name: z.string(), ...marks }))
    .max(50),
  next_after: z.uuid().nullable(),
});
