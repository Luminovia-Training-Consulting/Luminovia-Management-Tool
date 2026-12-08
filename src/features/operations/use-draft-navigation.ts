import { useEffect, useRef } from "react";
import { useBlocker } from "react-router-dom";

/** Keep the mounted editor available until its save confirms or the user explicitly leaves. */
export function useDraftNavigation(pending: boolean) {
  const approved = useRef(false);
  const blocker = useBlocker(
    ({ currentLocation, nextLocation }) =>
      pending &&
      !approved.current &&
      (currentLocation.pathname !== nextLocation.pathname ||
        currentLocation.search !== nextLocation.search ||
        currentLocation.hash !== nextLocation.hash),
  );
  useEffect(() => {
    if (!pending && blocker.state === "blocked") blocker.proceed();
  }, [blocker, pending]);
  function leave(action: () => void) {
    approved.current = true;
    try {
      action();
    } finally {
      approved.current = false;
    }
  }
  return { blocker, leave };
}
