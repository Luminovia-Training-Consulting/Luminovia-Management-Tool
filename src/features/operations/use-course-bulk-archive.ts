import { useMemo, useState } from "react";
import {
  type QueryClient,
  useMutation,
  useQueryClient,
} from "@tanstack/react-query";
import { requireOnline } from "../../lib/online";
import { db } from "../../lib/supabase";
import {
  courseBulkBatchLimit,
  type CourseBulkArchiveItem,
} from "./course-bulk-archive-schema";

/** Refresh the run, calendar and workspace views affected by a visibility write. */
export function refreshCourseArchiveViews(client: QueryClient) {
  for (const queryKey of [
    ["operations", "runs"],
    ["operations", "calendar-runs"],
    ["course-workspaces"],
    ["course-workspace"],
    ["academy-course-archive"],
  ]) {
    void client.invalidateQueries({ queryKey });
  }
}

export function useCourseBulkArchive(
  items: CourseBulkArchiveItem[],
  onSaved?: () => void,
) {
  const client = useQueryClient();
  const [selected, setSelected] = useState<Map<string, CourseBulkArchiveItem>>(
    () => new Map(),
  );
  const [preview, setPreview] = useState<{
    archive: boolean;
    items: CourseBulkArchiveItem[];
    hasRemaining: boolean;
  }>();
  const displayed = useMemo(
    () => new Map(items.map((item) => [item.id, item])),
    [items],
  );
  const selection = useMemo(
    () =>
      Array.from(selected.values(), (item) => displayed.get(item.id) ?? item),
    [selected, displayed],
  );
  const nextBatch = selection.slice(0, courseBulkBatchLimit);
  // The archive RPC requires at least two records. Leave a pair for the final
  // confirmation when a full batch would otherwise leave one selected course.
  const archiveBatch =
    selection.length === courseBulkBatchLimit + 1
      ? nextBatch.slice(0, -1)
      : nextBatch;
  function remove(ids: readonly string[]) {
    setSelected((current) => {
      const next = new Map(current);
      for (const id of ids) next.delete(id);
      return next;
    });
  }
  const save = useMutation({
    mutationFn: async (review: NonNullable<typeof preview>) => {
      requireOnline();
      const { data, error } = await db().rpc("archive_course_runs", {
        p_items: review.items.map(
          ({ id, published, archived_at, organisation_id }) => ({
            id,
            published,
            archived_at,
            organisation_id,
          }),
        ),
        p_archive: review.archive,
      });
      if (error) throw error;
      if (data !== review.items.length)
        throw new Error("invalid_archive_receipt");
    },
    onSuccess: (_result, review) => {
      setPreview(undefined);
      remove(review.items.map(({ id }) => id));
      onSaved?.();
      refreshCourseArchiveViews(client);
    },
  });
  return {
    selected,
    selection,
    nextBatch,
    archiveBatch,
    preview,
    save,
    setSelected: (item: CourseBulkArchiveItem, checked: boolean) => {
      setSelected((current) => {
        const next = new Map(current);
        if (checked) next.set(item.id, item);
        if (!checked) next.delete(item.id);
        return next;
      });
    },
    // Replace the exact reviewed scope when the user selects a whole list or
    // filter. Earlier selections hidden by a different filter stay out of it.
    replaceSelection: (items: readonly CourseBulkArchiveItem[]) => {
      setSelected(new Map(items.map((item) => [item.id, item])));
    },
    clear: () => setSelected(new Map()),
    remove,
    review: (archive: boolean) => {
      save.reset();
      setPreview({
        archive,
        items: archiveBatch,
        hasRemaining: archiveBatch.length < selection.length,
      });
    },
    close: () => setPreview(undefined),
  };
}
