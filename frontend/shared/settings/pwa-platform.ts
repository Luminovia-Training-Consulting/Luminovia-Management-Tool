/** Detect iPhone/iPad installation separately from feature support for Web Push. */
export function isAppleMobile() {
  return (
    typeof navigator !== "undefined" &&
    (/iPad|iPhone|iPod/.test(navigator.userAgent) ||
      (/Macintosh/.test(navigator.userAgent) && navigator.maxTouchPoints > 1))
  );
}

/** iPadOS desktop-style Safari can expose standalone only on Navigator. */
export function isStandaloneWebApp() {
  return (
    typeof window !== "undefined" &&
    (window.matchMedia?.("(display-mode: standalone)").matches === true ||
      (navigator as Navigator & { standalone?: boolean }).standalone === true)
  );
}
