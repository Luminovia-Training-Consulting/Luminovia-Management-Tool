import type { ReactNode } from "react";

/** Keep long schedules within the surrounding view and reachable by keyboard. */
export function SessionScroll({
  label,
  children,
}: {
  label: string;
  children: ReactNode;
}) {
  return (
    <div
      className="session-scroll"
      role="region"
      aria-label={label}
      tabIndex={0}
      onKeyDown={(event) => {
        if (
          event.target !== event.currentTarget ||
          event.altKey ||
          event.ctrlKey ||
          event.metaKey ||
          event.shiftKey ||
          (event.key !== "Home" && event.key !== "End")
        ) {
          return;
        }
        const region = event.currentTarget;
        if (region.scrollHeight <= region.clientHeight) return;
        // Keep the scroll at the selected end of this region even when the
        // surrounding form is also scrollable.
        event.preventDefault();
        region.scrollTop = event.key === "Home" ? 0 : region.scrollHeight;
      }}
    >
      {children}
    </div>
  );
}
