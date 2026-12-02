import { useEffect } from "react";

const maximumDelay = 2_147_483_647;

/** Refresh a local view at its next time boundary without polling or refetching. */
export function useDeadlineClock(
  deadline: number,
  refresh: (now: number) => void,
) {
  useEffect(() => {
    if (!Number.isFinite(deadline)) return;
    let timer: number;
    let pending = true;

    function refreshIfDue() {
      const now = Date.now();
      if (!pending || now < deadline) return;
      pending = false;
      window.clearTimeout(timer);
      refresh(now);
    }

    function schedule() {
      timer = window.setTimeout(
        () => {
          refreshIfDue();
          if (pending) schedule();
        },
        Math.min(Math.max(0, deadline - Date.now()), maximumDelay),
      );
    }

    // Timers can be suspended while the tab is hidden or the device sleeps.
    function catchUp() {
      if (document.visibilityState !== "hidden") refreshIfDue();
    }

    schedule();
    window.addEventListener("focus", catchUp);
    document.addEventListener("visibilitychange", catchUp);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener("focus", catchUp);
      document.removeEventListener("visibilitychange", catchUp);
    };
  }, [deadline, refresh]);
}
