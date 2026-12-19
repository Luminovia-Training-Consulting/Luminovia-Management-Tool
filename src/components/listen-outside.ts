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
    if (
      !event.isTrusted &&
      target instanceof HTMLAnchorElement &&
      target.hasAttribute("download")
    )
      return;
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

// Radix handles Escape in capture, before the React key handler. Let it
// reach the same controlled dismissal as a click outside the disclosure.
const dismissHandlers = new WeakMap<HTMLDetailsElement, () => void>();

/** Close just the active menu and preserve its opener for keyboard navigation. */
export function dismissPanel(panel: HTMLDetailsElement, restoreFocus = false) {
  if (!panel.open) return;
  const dismiss = dismissHandlers.get(panel);
  if (dismiss) dismiss();
  else panel.open = false;
  if (restoreFocus)
    panel.querySelector<HTMLElement>(":scope > summary")?.focus();
}

/** Install the document listener only while open, and remove all handlers on unmount. */
export function watchPanel(panel: HTMLDetailsElement, onDismiss?: () => void) {
  if (onDismiss) dismissHandlers.set(panel, onDismiss);
  let stop: (() => void) | undefined;
  const sync = () => {
    stop?.();
    stop = panel.open
      ? listenOutside(panel, () => dismissPanel(panel))
      : undefined;
  };
  sync();
  panel.addEventListener("toggle", sync);
  return () => {
    dismissHandlers.delete(panel);
    panel.removeEventListener("toggle", sync);
    stop?.();
  };
}
