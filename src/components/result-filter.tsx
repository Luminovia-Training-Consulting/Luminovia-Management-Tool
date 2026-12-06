/** Keep optional list controls at their results using an accessible native disclosure. */
import { SlidersHorizontal } from "lucide-react";
import { useId, useRef, type ReactNode } from "react";
import "./result-filter.css";

/** Escape closes the panel and returns focus to its trigger without resetting the form. */
export function ResultFilter({
  label,
  activeCount = 0,
  open,
  onExpand,
  children,
}: {
  label: string;
  activeCount?: number;
  open?: boolean;
  onExpand?: () => void;
  children: ReactNode;
}) {
  const trigger = useRef<HTMLElement>(null);
  const panelId = useId();
  return (
    <details
      className="result-filter"
      open={open}
      onToggle={(event) => {
        if (event.currentTarget.open) onExpand?.();
      }}
      onKeyDown={(event) => {
        if (event.key === "Escape" && event.currentTarget.open) {
          event.preventDefault();
          event.currentTarget.open = false;
          trigger.current?.focus();
        }
      }}
    >
      <summary ref={trigger} aria-controls={panelId}>
        <SlidersHorizontal size={17} aria-hidden="true" />
        {label}
        {activeCount > 0 && (
          <span className="result-filter-count">{activeCount}</span>
        )}
      </summary>
      <div className="result-filter-panel" id={panelId}>
        {children}
      </div>
    </details>
  );
}
