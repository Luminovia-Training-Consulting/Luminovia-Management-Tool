import { useCallback, type ComponentPropsWithoutRef } from "react";
import { dismissPanel, watchPanel } from "./listen-outside";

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
      return watchPanel(panel, onDismiss);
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
        dismissPanel(panel, true);
      }}
    />
  );
}
