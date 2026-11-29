import { useTranslation } from "react-i18next";

declare const __PORTAL_BUILD_VERSION__: {
  number: number | null;
  revision: string | null;
};

/** Report the currently loaded frontend, including a still-running installed PWA. */
export function PortalVersion() {
  const { t } = useTranslation();
  const { number, revision } = __PORTAL_BUILD_VERSION__;

  return (
    <small className="portal-version" title={revision ?? undefined}>
      {number === null
        ? [t("portalBuild"), revision].filter(Boolean).join(" ")
        : `${t("portalVersion")} v${number}`}
    </small>
  );
}
