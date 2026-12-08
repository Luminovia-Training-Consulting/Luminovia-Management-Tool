import { useTranslation } from "react-i18next";

/** Skip navigation while preserving the application's selected section fragment. */
export function SkipToContent({ targetId }: { targetId: string }) {
  const { t } = useTranslation();
  return (
    <a
      className="skip-link"
      href={`#${targetId}`}
      onClick={(event) => {
        if (
          event.button !== 0 ||
          event.altKey ||
          event.ctrlKey ||
          event.metaKey ||
          event.shiftKey
        )
          return;
        const target = document.getElementById(targetId);
        if (!target) return;
        event.preventDefault();
        target.focus({ preventScroll: true });
        target.scrollIntoView?.({ block: "start" });
      }}
    >
      {t("skip")}
    </a>
  );
}
