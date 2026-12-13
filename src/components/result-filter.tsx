/** Keep optional list controls at their results using an accessible native disclosure. */
import { DismissiblePanel } from "./dismissible-panel";
import { SlidersHorizontal } from "lucide-react";
import { useId, type ReactNode } from "react";
import "./result-filter.css";

/** Escape closes the panel and returns focus to its trigger without resetting the form. */
export function ResultFilter({
  label,
  activeCount = 0,
  open,
  onExpand,
  onOpenChange,
  children,
}: {
  label: string;
  activeCount?: number;
  open?: boolean;
  onExpand?: () => void;
  onOpenChange?: (open: boolean) => void;
  children: ReactNode;
}) {
  const panelId = useId();
  return (
    <DismissiblePanel
      className="result-filter"
      open={open}
      onToggle={(event) => {
        if (event.target !== event.currentTarget) return;
        const expanded = event.currentTarget.open;
        onOpenChange?.(expanded);
        if (expanded) onExpand?.();
      }}
    >
      <summary aria-controls={panelId}>
        <SlidersHorizontal size={17} aria-hidden="true" />
        {label}
        {activeCount > 0 && (
          <span className="result-filter-count">{activeCount}</span>
        )}
      </summary>
      <div className="result-filter-panel" id={panelId}>
        {children}
      </div>
    </DismissiblePanel>
  );
}
