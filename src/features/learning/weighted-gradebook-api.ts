/** Native course result queries and compare-and-swap mutations. */
import { queryOptions } from "@tanstack/react-query";
import { requireOnline } from "../../lib/online";
import { db } from "../../lib/supabase";
import {
  weightedGradebookResult,
  weightedGradeCommand,
  weightedGradeReceipt,
  type WeightedGradeCommand,
} from "./weighted-gradebook-schema";

export const weightedGradebookKey = (actor: string, run: string) =>
  ["weighted-course-gradebook", actor, run] as const;

/** Keep named learner and release history data scoped to authenticated queries. */
export const weightedGradebookQuery = (
  actor: string,
  run: string,
  learner: string | null,
  before: number | null = null,
) =>
  queryOptions({
    queryKey: [...weightedGradebookKey(actor, run), learner, before],
    queryFn: async ({ signal }) => {
      requireOnline();
      const { data, error } = await db()
        .rpc("course_weighted_gradebook", {
          p_run_id: run,
          p_user_id: learner,
          p_before_revision: before,
        })
        .abortSignal(signal);
      if (error) throw error;
      return weightedGradebookResult.parse(data);
    },
    retry: false,
    gcTime: 0,
  });

/** Read the expected counter for the object that the command will revise. */
function reviewedVersion(command: WeightedGradeCommand) {
  switch (command.p_action) {
    case "policy":
      return command.p_expected_policy;
    case "exempt":
      return command.p_payload.expected_exemption;
    case "review":
      return command.p_payload.expected_review;
    case "release":
      return command.p_payload.expected_release;
  }
}

/** Validate the receipt before the gradebook clears the submitted draft. */
export async function saveWeightedGrade(command: WeightedGradeCommand) {
  requireOnline();
  const reviewed = weightedGradeCommand.parse(command);
  const { data, error } = await db().rpc(
    "course_weighted_gradebook_command",
    reviewed,
  );
  if (error) throw error;
  const receipt = weightedGradeReceipt.parse(data);
  if (receipt.version !== reviewedVersion(reviewed) + 1)
    throw new Error("Unconfirmed weighted grade revision");
  return receipt;
}
