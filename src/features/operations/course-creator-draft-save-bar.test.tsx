import { act, cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { DraftSaveBar } from "./course-creator-drafts";

function deferredWrite() {
  let resolve!: () => void;
  let reject!: (error: Error) => void;
  const promise = new Promise<void>((finish, fail) => {
    resolve = finish;
    reject = fail;
  });
  return { promise, resolve, reject };
}

describe("course and offer draft save guard", () => {
  afterEach(() => {
    cleanup();
    vi.useRealTimers();
  });

  it.each(["confirmed", "unconfirmed"] as const)(
    "keeps an undo protected while the previous write is %s",
    async (result) => {
      vi.useFakeTimers();
      const original = { title: "Original" };
      const edit = { title: "Edited" };
      const previousWrite = deferredWrite();
      const undoWrite = deferredWrite();
      const write = vi
        .fn<(snapshot: typeof original) => Promise<void>>()
        .mockReturnValueOnce(previousWrite.promise)
        .mockReturnValueOnce(undoWrite.promise);
      const onPendingChange = vi.fn();
      const onReload = vi.fn();
      const saveBar = (snapshot: typeof original) => (
        <DraftSaveBar
          snapshot={snapshot}
          saver={{ status: "saved", write }}
          busy={false}
          onReload={onReload}
          onPendingChange={onPendingChange}
        />
      );

      const { rerender } = render(saveBar(original));
      expect(onPendingChange).toHaveBeenLastCalledWith(false);
      rerender(saveBar(edit));
      await act(() => vi.advanceTimersByTimeAsync(650));
      expect(write).toHaveBeenCalledExactlyOnceWith(edit);
      rerender(saveBar(original));
      expect(onPendingChange).toHaveBeenLastCalledWith(true);
      expect(screen.queryByRole("button")).not.toBeInTheDocument();
      expect(screen.getByRole("status")).toHaveTextContent(
        "Änderungen noch offen.",
      );
      const beforeUnload = new Event("beforeunload", { cancelable: true });
      window.dispatchEvent(beforeUnload);
      expect(beforeUnload.defaultPrevented).toBe(true);

      await act(async () => {
        if (result === "confirmed") previousWrite.resolve();
        else previousWrite.reject(new Error("Save result unavailable"));
      });
      expect(onPendingChange).toHaveBeenLastCalledWith(true);
      await act(() => vi.advanceTimersByTimeAsync(650));
      expect(write.mock.calls).toEqual([[edit], [original]]);
      await act(async () => undoWrite.resolve());

      expect(onPendingChange).toHaveBeenLastCalledWith(false);
      const afterSave = new Event("beforeunload", { cancelable: true });
      window.dispatchEvent(afterSave);
      expect(afterSave.defaultPrevented).toBe(false);
    },
  );
});
