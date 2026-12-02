import { useState } from "react";
import { useMutation, type UseQueryResult } from "@tanstack/react-query";
import { requireOnline } from "../../lib/online";
import { isTemporaryReadError } from "../../lib/paged-read";

/** Keep an authorised editor mounted through a temporary refresh failure. */
export function usePreferenceEditorData<T>(query: UseQueryResult<T>) {
  const [rejected, setRejected] = useState(false);
  const temporary = isTemporaryReadError(query.error);
  if (rejected && query.isSuccess) setRejected(false);
  if (!rejected && query.isError && !temporary) setRejected(true);

  if (query.isSuccess) return query.data;
  return !rejected && temporary && query.isRefetchError
    ? query.data
    : undefined;
}

/** Replace an editor's draft only after an explicit, confirmed reload. */
export function usePreferenceReload<T>(
  reload: () => Promise<T | undefined>,
  reset: (data: T) => void,
  clearSave: () => void,
) {
  return useMutation({
    mutationFn: async () => {
      requireOnline();
      const data = await reload();
      if (data === undefined) throw new Error("preference_reload_failed");
      return data;
    },
    onSuccess: (data) => {
      reset(data);
      clearSave();
    },
  });
}
