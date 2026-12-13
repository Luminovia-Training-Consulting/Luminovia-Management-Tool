/** Resolve portable names against staff-visible platform accounts once per distinct lecturer. */
import { useQueries } from "@tanstack/react-query";
import { useMemo } from "react";
import {
  courseJsonLecturerCandidateLimit,
  courseJsonLecturerCandidatesQuery,
} from "./course-json-lecturer-candidates";
import type { CourseJsonLecturerAccount } from "./course-json-lecturer-picker";
import type { CourseJsonPackage } from "./course-json-package";

type Offer = CourseJsonPackage["offer"];
type Resolution = {
  account?: CourseJsonLecturerAccount;
  issue?:
    | "batchLecturerLoading"
    | "internalAccountRequired"
    | "batchLecturerLoadError";
};

export function useInternalCourseAccounts(
  actor: string,
  names: readonly string[],
  enabled: boolean,
) {
  // Bound directory traffic for untrusted archives. Remaining names can be chosen manually.
  const searches = useMemo(
    () =>
      enabled
        ? [...new Set(names)].filter((name) => name.length <= 120).slice(0, 8)
        : [],
    [enabled, names],
  );
  const combine = useMemo(
    () =>
      (
        results: readonly {
          isPending: boolean;
          isError: boolean;
          data?: { id: string; display_name: string }[];
        }[],
      ) =>
        results.map(({ data, isPending, isError }, index): Resolution => {
          if (isPending) return { issue: "batchLecturerLoading" };
          if (isError || !data) return { issue: "batchLecturerLoadError" };
          const exact = data.filter(
            (row) =>
              row.display_name.trim().toLowerCase() ===
              searches[index].toLowerCase(),
          );
          // A truncated directory result cannot prove uniqueness.
          if (
            data.length >= courseJsonLecturerCandidateLimit ||
            exact.length !== 1
          )
            return { issue: "internalAccountRequired" };
          return {
            account: {
              account_id: exact[0].id,
              display_name: exact[0].display_name,
            },
          };
        }),
    [searches],
  );
  const accounts = useQueries({
    queries: searches.map((name) => ({
      ...courseJsonLecturerCandidatesQuery(actor, [], [], name),
      refetchOnWindowFocus: false,
    })),
    combine,
  });
  return useMemo(
    () =>
      (offer: Offer): Resolution => {
        if (!offer?.internal_customer_price) return {};
        const index = searches.indexOf(offer.assignee?.display_name ?? "");
        const result = accounts[index];
        if (
          !result ||
          (result.account &&
            offer.assignee?.account_id &&
            offer.assignee.account_id.toLowerCase() !==
              result.account.account_id.toLowerCase())
        )
          return { issue: "internalAccountRequired" };
        return result;
      },
    [accounts, searches],
  );
}
