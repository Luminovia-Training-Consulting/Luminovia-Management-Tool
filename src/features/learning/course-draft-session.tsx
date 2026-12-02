/** Preserve an unsaved curriculum only during the current actor and course route. */
import {
  useCallback,
  useEffect,
  useState,
  type ReactNode,
  type SetStateAction,
} from "react";
import type { CourseCreatorSnapshot } from "../operations/course-creator-drafts-schema";
import {
  ClearCourseDraftContext,
  CourseCreatorRecoveryContext,
  CourseDraftContext,
  type LocalCourseDraft,
} from "./course-draft-context";

function emptyDraftScope(scope: string) {
  let creatorSnapshot: CourseCreatorSnapshot | null = null;
  // This guard stays active when the connection gate hides the editor.
  const warn = (event: BeforeUnloadEvent) => {
    event.preventDefault();
    event.returnValue = "";
  };
  return {
    scope,
    visit: Symbol(),
    draft: null as LocalCourseDraft | null,
    creatorRecovery: {
      read: () => creatorSnapshot,
      remember: (snapshot: CourseCreatorSnapshot | null) => {
        if (snapshot && !creatorSnapshot)
          window.addEventListener("beforeunload", warn);
        else if (!snapshot && creatorSnapshot)
          window.removeEventListener("beforeunload", warn);
        creatorSnapshot = snapshot;
      },
    },
  };
}

export function CourseDraftSession({
  scope,
  children,
}: {
  scope: string;
  children: ReactNode;
}) {
  const [entry, setEntry] = useState(() => emptyDraftScope(scope));
  if (entry.scope !== scope) setEntry(emptyDraftScope(scope));
  const { draft, visit, creatorRecovery } = entry;
  const setDraft = useCallback(
    (update: SetStateAction<LocalCourseDraft | null>) => {
      setEntry((current) => {
        // An earlier editor's pending reply cannot mutate a different visit.
        if (current.visit !== visit) return current;
        const next =
          typeof update === "function" ? update(current.draft) : update;
        return next === current.draft ? current : { ...current, draft: next };
      });
    },
    [visit],
  );
  const clearDraft = useCallback(() => {
    creatorRecovery.remember(null);
    setDraft(null);
  }, [creatorRecovery, setDraft]);
  useEffect(() => () => creatorRecovery.remember(null), [creatorRecovery]);
  return (
    <ClearCourseDraftContext.Provider value={clearDraft}>
      <CourseDraftContext.Provider value={[draft, setDraft]}>
        <CourseCreatorRecoveryContext.Provider value={creatorRecovery}>
          {children}
        </CourseCreatorRecoveryContext.Provider>
      </CourseDraftContext.Provider>
    </ClearCourseDraftContext.Provider>
  );
}
