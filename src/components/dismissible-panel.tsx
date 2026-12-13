import { useCallback, type ComponentPropsWithoutRef } from "react";
import { listenOutside } from "./listen-outside";

/** Close transient menus without removing their fields or submitting a form. */
export function DismissiblePanel({
  onDismiss,
  ...props
}: Omit<ComponentPropsWithoutRef<"details">, "onKeyDown"> & {
  onDismiss?: () => void;
}) {
  const attach = useCallback(
    (panel: HTMLDetailsElement | null) => {
      if (!panel) return;
      let stop: (() => void) | undefined;
      const sync = () => {
        stop?.();
        stop = panel.open
          ? listenOutside(panel, () => {
              if (!panel.open) return;
              if (onDismiss) onDismiss();
              else panel.open = false;
            })
          : undefined;
      };
      sync();
      panel.addEventListener("toggle", sync);
      return () => {
        panel.removeEventListener("toggle", sync);
        stop?.();
      };
    },
    [onDismiss],
  );
  return (
    <details
      {...props}
      ref={attach}
      data-dismissible-panel=""
      onKeyDown={(event) => {
        const panel = event.currentTarget;
        if (
          event.key !== "Escape" ||
          event.defaultPrevented ||
          !panel.open ||
          !(event.target instanceof Node) ||
          !panel.contains(event.target)
        )
          return;
        event.preventDefault();
        event.stopPropagation();
        if (onDismiss) onDismiss();
        else panel.open = false;
        panel.querySelector("summary")?.focus();
      }}
    />
  );
}
