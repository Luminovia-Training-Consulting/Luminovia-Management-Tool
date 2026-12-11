/** Keep cursor history scoped to the current assignment case list. */
import { useState } from "react";
import type { AssignmentChangeCaseCursor } from "./schema";

/** Reopen previously visited pages by their server-issued cursor. */
export function useCasePageNavigation(scope: string) {
  const [pages, setPages] = useState<{
    scope: string;
    cursors: AssignmentChangeCaseCursor[];
  }>({ scope, cursors: [] });
  const cursors = pages.scope === scope ? pages.cursors : [];
  return {
    cursor: cursors.at(-1),
    hasPrevious: cursors.length > 0,
    previous: () => setPages({ scope, cursors: cursors.slice(0, -1) }),
    next: (cursor: AssignmentChangeCaseCursor) =>
      setPages({ scope, cursors: [...cursors, cursor] }),
    reset: () => setPages({ scope, cursors: [] }),
  };
}
