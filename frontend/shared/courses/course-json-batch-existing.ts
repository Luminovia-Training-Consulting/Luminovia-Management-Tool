import { z } from "zod";
const candidateKind = z.enum(["course_run", "job", "course_template"]);
const match = z.strictObject({
  id: z.uuid(),
  label: z.string(),
  kind: z.union([candidateKind, z.literal("client_request")]),
});
export const courseJsonMatchResults = z.record(
  z.string(),
  z.array(match).max(8),
);

export type CourseJsonExistingCandidate = {
  key: string;
  organisation_id: string | null;
  kind: z.infer<typeof candidateKind>;
  title: string;
  sessions: { starts_at: string; ends_at: string }[];
};
export type CourseJsonExistingMatch = z.infer<typeof match>;
