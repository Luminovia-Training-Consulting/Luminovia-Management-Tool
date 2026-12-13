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
