/** Keep secondary controls out of the primary toolbar while preserving native disclosure focus. */
import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown } from "lucide-react";
import "./more-actions.css";

export function MoreActions({ children }: { children: ReactNode }) {
  const { t } = useTranslation();
  const [opened, setOpened] = useState(false);
  return (
    <details
      className="more-actions"
      onToggle={(event) => {
        if (event.target === event.currentTarget && event.currentTarget.open)
          setOpened(true);
      }}
      onKeyDown={(event) => {
        const disclosure = event.currentTarget;
        // Portalled dialogs handle Escape separately and return to their trigger.
        if (
          event.key !== "Escape" ||
          event.defaultPrevented ||
          !disclosure.open ||
          !(event.target instanceof Node) ||
          !disclosure.contains(event.target)
        )
          return;
        event.preventDefault();
        event.stopPropagation();
        disclosure.open = false;
        disclosure.querySelector("summary")?.focus();
      }}
    >
      <summary className="button button-ghost">
        {t("moreActions")}
        <ChevronDown size={16} aria-hidden="true" />
      </summary>
      {opened && <div className="more-actions-content">{children}</div>}
    </details>
  );
}
