import { z } from "zod";

export const instructorRatingOverviewRowSchema = z.strictObject({
  lecturer_id: z.uuid(),
  lecturer_name: z.string(),
  average_score: z.number().min(1).max(5).nullable(),
  rating_count: z.number().int().nonnegative(),
});

export const instructorRatingOverviewSchema = z
  .array(instructorRatingOverviewRowSchema)
  .refine((rows) =>
    rows.every(({ average_score, rating_count }) =>
      rating_count === 0 ? average_score === null : average_score !== null,
    ),
  );
