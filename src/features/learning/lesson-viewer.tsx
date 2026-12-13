/** Resize in place so changing the reading height never reloads an active lesson. */
import { useState, type ReactElement } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../../components/ui/button";
import "./i18n";
import "./lesson-viewer.css";

export function LessonViewer({ children }: { children: ReactElement }) {
  const { t } = useTranslation("learning");
  const [large, setLarge] = useState(false);
  return (
    <div className="lesson-viewer" data-large={large || undefined}>
      <Button
        type="button"
        variant="secondary"
        aria-pressed={large}
        onClick={() => setLarge((value) => !value)}
      >
        {t("lessonLargeView")}
      </Button>
      {children}
    </div>
  );
}
