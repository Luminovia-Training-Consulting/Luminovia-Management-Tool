/** Presentational navigation links for the portal shell. */
import type { FocusEvent, MouseEvent } from "react";
import { NavLink } from "react-router-dom";
import type { LucideIcon } from "lucide-react";

export type PortalNavigationItem = {
  to: string;
  label: string;
  icon: LucideIcon;
  end?: boolean;
  sectionActive?: boolean;
  suppressActive?: boolean;
};

/** Render only the caller-supplied entries; authorization stays with the caller. */
export function PortalNavigation({
  items,
  ariaLabel,
  ariaDescribedBy,
  id,
  collapsed = false,
  onItemFocus,
  onItemMouseLeave,
  onItemBlur,
  onItemClick,
  renderLabel = (label: string) => label,
}: {
  items: PortalNavigationItem[];
  ariaLabel: string;
  ariaDescribedBy?: string;
  id?: string;
  collapsed?: boolean;
  onItemFocus?: (label: string, element: HTMLAnchorElement) => void;
  onItemMouseLeave?: (
    event: MouseEvent<HTMLAnchorElement>,
    label: string,
  ) => void;
  onItemBlur?: (event: FocusEvent<HTMLAnchorElement>, label: string) => void;
  onItemClick?: () => void;
  renderLabel?: (label: string) => string;
}) {
  return (
    <nav
      id={id}
      aria-label={ariaLabel}
      aria-describedby={collapsed ? ariaDescribedBy : undefined}
    >
      {items.map(
        ({ to, icon: Icon, label, end, sectionActive, suppressActive }) => (
          <NavLink
            key={to}
            to={to}
            end={end ?? to === "/"}
            className={({ isActive }) =>
              (isActive && !suppressActive) || sectionActive ? "active" : ""
            }
            aria-current={
              suppressActive ? false : sectionActive ? "page" : undefined
            }
            aria-label={collapsed ? renderLabel(label) : undefined}
            aria-describedby={collapsed ? ariaDescribedBy : undefined}
            onMouseEnter={(event) => onItemFocus?.(label, event.currentTarget)}
            onMouseLeave={(event) => onItemMouseLeave?.(event, label)}
            onFocus={(event) => onItemFocus?.(label, event.currentTarget)}
            onBlur={(event) => onItemBlur?.(event, label)}
            onClick={onItemClick}
          >
            <Icon size={20} aria-hidden="true" />
            <span className="sidebar-link-label">{renderLabel(label)}</span>
          </NavLink>
        ),
      )}
    </nav>
  );
}
