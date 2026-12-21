import { type InfiniteData, infiniteQueryOptions } from "@tanstack/react-query";

import { db } from "../../lib/supabase";
import {
  pageSchema,
  type PickerPage,
  type JobPickerCursor,
} from "../../../frontend/shared/jobs/job-picker.ts";
export type { JobPickerOption } from "../../../frontend/shared/jobs/job-picker.ts";

export type JobPickerPurpose = "job_attachment" | "participant_course";
type PickerQueryKey = readonly [
  "job-picker",
  string,
  JobPickerPurpose,
  string,
  string,
];
export const jobPickerQuery = (
  actor: string,
  purpose: JobPickerPurpose,
  search: string,
  selected: string,
) =>
  infiniteQueryOptions<
    PickerPage,
    Error,
    InfiniteData<PickerPage>,
    PickerQueryKey,
    JobPickerCursor | null
  >({
    queryKey: ["job-picker", actor, purpose, search, selected],
    initialPageParam: null as JobPickerCursor | null,
    // Keep the same native control/focus while validating a changed selection.
    // Never borrow another actor, purpose or search's private results.
    placeholderData: (previous, previousQuery) =>
      previousQuery?.queryKey[1] === actor &&
      previousQuery.queryKey[2] === purpose &&
      previousQuery.queryKey[3] === search
        ? previous
        : undefined,
    queryFn: async ({ pageParam, signal }) => {
      const { data, error } = await db()
        .rpc("job_picker", {
          p_purpose: purpose,
          p_search: search,
          p_cursor: pageParam,
          p_limit: 40,
          p_selected_id: selected || null,
        })
        .abortSignal(signal);
      if (error) throw error;
      const page = pageSchema.parse(data);
      if (
        page.selected?.id !== (selected || undefined) &&
        page.selected !== null
      )
        throw Error("Invalid selected picker identity");
      if (
        purpose === "participant_course" &&
        [...page.items, ...(page.selected ? [page.selected] : [])].some(
          (item) => !item.course_run_id,
        )
      )
        throw Error("Course picker requires a real course run");
      return page;
    },
    getNextPageParam: (page) =>
      page.has_more ? (page.next_cursor ?? undefined) : undefined,
    staleTime: 15000,
  });
