/** A resumed tab catches up to an elapsed deadline without waiting for a suspended timer. */
import { act, renderHook } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { useDeadlineClock } from "./deadline-clock";

it("refreshes once when the browser returns after the deadline", () => {
  vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
  const visibility = vi.spyOn(document, "visibilityState", "get");
  try {
    visibility.mockReturnValue("visible");
    const deadline = Date.now() + 60_000;
    const refresh = vi.fn();
    const { unmount } = renderHook(() => useDeadlineClock(deadline, refresh));

    act(() => window.dispatchEvent(new Event("focus")));
    expect(refresh).not.toHaveBeenCalled();

    vi.setSystemTime(deadline + 1);
    visibility.mockReturnValue("hidden");
    act(() => document.dispatchEvent(new Event("visibilitychange")));
    expect(refresh).not.toHaveBeenCalled();

    visibility.mockReturnValue("visible");
    act(() => {
      document.dispatchEvent(new Event("visibilitychange"));
      window.dispatchEvent(new Event("focus"));
      vi.advanceTimersByTime(60_000);
    });
    expect(refresh).toHaveBeenCalledExactlyOnceWith(deadline + 1);
    unmount();
    expect(vi.getTimerCount()).toBe(0);
  } finally {
    visibility.mockRestore();
    vi.useRealTimers();
  }
});
