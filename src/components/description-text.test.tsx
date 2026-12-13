/** Check the document order and accessible expansion of long course copy. */
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";
import i18n from "../lib/i18n";
import { DescriptionText } from "./description-text";

afterEach(cleanup);

it("shows the complete original description on demand and can collapse it again", async () => {
  await i18n.changeLanguage("de");
  const copy = [
    "Einführung",
    "Vorbereitung",
    "Aufgaben",
    "Ablauf",
    "Abschluss",
  ].join("\n");
  render(<DescriptionText text={copy} />);

  const toggle = screen.getByRole("button", {
    name: "Gesamte Beschreibung anzeigen",
  });
  const paragraph = document.getElementById(
    toggle.getAttribute("aria-controls")!,
  );
  expect(toggle.compareDocumentPosition(paragraph!)).toBe(
    Node.DOCUMENT_POSITION_FOLLOWING,
  );
  toggle.focus();
  expect(toggle).toHaveAttribute("aria-expanded", "false");
  expect(paragraph?.textContent).not.toContain("Abschluss");

  fireEvent.click(toggle);
  expect(toggle).toHaveAccessibleName("Beschreibung einklappen");
  expect(toggle).toHaveAttribute("aria-expanded", "true");
  expect(toggle).toHaveFocus();
  expect(paragraph?.textContent).toBe(copy);

  fireEvent.click(toggle);
  expect(toggle).toHaveAttribute("aria-expanded", "false");
  expect(paragraph?.textContent).not.toContain("Abschluss");
});

it("keeps a complete word ending at the preview boundary and preserves astral characters", () => {
  const beginning = "🌊".repeat(414) + " Kurs!";
  const text = beginning + " Weitere Inhalte".repeat(10000);
  render(<DescriptionText text={text} />);
  const toggle = screen.getByRole("button");
  const content = document.getElementById(
    toggle.getAttribute("aria-controls")!,
  );
  expect(content?.textContent).toBe(beginning + "…");
  fireEvent.click(toggle);
  expect(content?.textContent).toBe(text);
});
