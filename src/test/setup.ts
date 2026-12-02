/**
 * Shared DOM matchers and the explicitly chosen language of the German UI fixtures.
 * Tests of a fresh browser clear this preference before loading i18n.
 */
import "@testing-library/jest-dom/vitest";

if (typeof window !== "undefined")
  window.localStorage.setItem("luminovia.language", "de");
