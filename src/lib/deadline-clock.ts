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
    function schedule() {
      timer = window.setTimeout(
        () => {
          const now = Date.now();
          if (now >= deadline) refresh(now);
          else schedule();
        },
        Math.min(Math.max(0, deadline - Date.now()), maximumDelay),
      );
    }
    schedule();
    return () => window.clearTimeout(timer);
  }, [deadline, refresh]);
}
