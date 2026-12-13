import { useCallback, type ComponentPropsWithoutRef } from "react";

/** Listen only while open. Use click so a layout shift cannot steal the outside action. */
export function listenOutside(
  panel: HTMLElement,
  dismiss: () => void,
  trigger?: HTMLElement | null,
) {
  const doc = panel.ownerDocument;
  function outside(event: MouseEvent) {
    const path = event.composedPath();
    if (path.includes(panel) || (trigger && path.includes(trigger))) return;
    // A child editor can be portalled outside the panel. Keep its opener
    // visible so the dialog can return focus when editing is finished.
    const target = event.target;
    if (target instanceof Element) {
      const dialog = target.closest(
        '[role="dialog"], [role="alertdialog"], dialog',
      );
      if (
        (dialog && !dialog.contains(panel)) ||
        target.closest(".dialog-overlay")
      )
        return;
    }
    dismiss();
  }
  doc.addEventListener("click", outside, true);
  return () => doc.removeEventListener("click", outside, true);
}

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
