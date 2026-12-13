/** Keep secondary controls out of the primary toolbar while preserving native disclosure focus. */
import { DismissiblePanel } from "./dismissible-panel";
import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Ellipsis } from "lucide-react";
import "./more-actions.css";

export function MoreActions({ children }: { children: ReactNode }) {
  const { t } = useTranslation();
  const [opened, setOpened] = useState(false);
  return (
    <DismissiblePanel
      className="more-actions"
      onToggle={(event) => {
        if (event.target === event.currentTarget && event.currentTarget.open)
          setOpened(true);
      }}
    >
      <summary className="button button-ghost">
        {t("moreActions")}
        <Ellipsis size={16} aria-hidden="true" />
      </summary>
      {opened && <div className="more-actions-content">{children}</div>}
    </DismissiblePanel>
  );
}
