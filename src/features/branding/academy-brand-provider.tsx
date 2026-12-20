import { useQuery } from "@tanstack/react-query";
import { type ReactNode, useLayoutEffect, useMemo } from "react";
import { useLocation } from "react-router-dom";
import { setI18nBrandName } from "../../lib/i18n";
import { installationBrand } from "../../lib/installation-brand";
import { useOnline } from "../../lib/online";
import { isConfigured } from "../../lib/supabase";
import {
  AcademyBrandContext,
  AcademyBrandLogoContext,
  useAcademyBrandingQuery,
} from "./academy-branding";
import { useAcademyLogoPng } from "./academy-logo";
import { setRuntimeBrand } from "./runtime-brand";

export function AcademyBrandProvider({ children }: { children: ReactNode }) {
  const online = useOnline();
  const { pathname } = useLocation();
  const onPublicHelp = pathname === "/help" || pathname.startsWith("/help/");
  const fetchBrand = Boolean(installationBrand.installationId) || !onPublicHelp;
  const logo = useAcademyLogoPng(fetchBrand);
  const branding = useQuery({
    ...useAcademyBrandingQuery(),
    enabled: fetchBrand && online && isConfigured,
  });
  const brandData =
    branding.data &&
    typeof branding.data === "object" &&
    !Array.isArray(branding.data)
      ? branding.data
      : null;
  const brand = useMemo(
    () => ({
      ...installationBrand,
      name:
        typeof brandData?.name === "string"
          ? brandData.name
          : installationBrand.name,
      shortName:
        typeof brandData?.short_name === "string"
          ? brandData.short_name
          : installationBrand.shortName,
      themeColor:
        typeof brandData?.theme_color === "string"
          ? brandData.theme_color
          : installationBrand.themeColor,
    }),
    [brandData],
  );
  useLayoutEffect(() => {
    const { style } = document.documentElement;
    const theme = document.querySelector('meta[name="theme-color"]');
    const appleTitle = document.querySelector(
      'meta[name="apple-mobile-web-app-title"]',
    );
    const previousTitle = document.title;
    const previousTheme = theme?.getAttribute("content");
    const previousAppleTitle = appleTitle?.getAttribute("content");
    const previousStyles = ["--portal-mobile-brand", "--academy-accent"].map(
      (name) => [
        name,
        style.getPropertyValue(name),
        style.getPropertyPriority(name),
      ],
    );
    document.title = brand.name;
    style.setProperty("--portal-mobile-brand", JSON.stringify(brand.shortName));
    style.setProperty("--academy-accent", brand.themeColor);
    theme?.setAttribute("content", brand.themeColor);
    appleTitle?.setAttribute("content", brand.shortName);
    setRuntimeBrand({ name: brand.name, shortName: brand.shortName });
    setI18nBrandName(brand.name);
    // Restore packaged branding when leaving the provider.
    return () => {
      document.title = previousTitle;
      if (previousTheme == null) theme?.removeAttribute("content");
      else theme?.setAttribute("content", previousTheme);
      if (previousAppleTitle == null) appleTitle?.removeAttribute("content");
      else appleTitle?.setAttribute("content", previousAppleTitle);
      for (const [name, value, priority] of previousStyles)
        style.setProperty(name, value, priority);
      setRuntimeBrand({
        name: installationBrand.name,
        shortName: installationBrand.shortName,
      });
      setI18nBrandName(installationBrand.name);
    };
  }, [brand]);
  useLayoutEffect(() => {
    const icon = document.querySelector<HTMLLinkElement>('link[rel="icon"]');
    const appleIcon = document.querySelector<HTMLLinkElement>(
      'link[rel="apple-touch-icon"]',
    );
    const customHref = logo ? `data:image/png;base64,${logo}` : null;
    if (icon) icon.href = customHref ?? installationBrand.favicon;
    if (appleIcon)
      appleIcon.href = customHref ?? installationBrand.appleTouchIcon;
    return () => {
      if (icon) icon.href = installationBrand.favicon;
      if (appleIcon) appleIcon.href = installationBrand.appleTouchIcon;
    };
  }, [logo]);
  return (
    <AcademyBrandContext value={brand}>
      <AcademyBrandLogoContext value={logo ?? null}>
        {children}
      </AcademyBrandLogoContext>
    </AcademyBrandContext>
  );
}
