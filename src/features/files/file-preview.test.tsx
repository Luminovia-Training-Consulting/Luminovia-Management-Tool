/** Synthetic byte responses exercise the shared preview without a live file service. */
import { Blob as NativeBlob } from "node:buffer";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import i18n from "../../lib/i18n";
import { saveBlob } from "../../lib/blob-download";
import { FilePreviewDialog } from "./file-preview";
import { previewMimeFromName } from "./preview-formats";

vi.mock("../../lib/blob-download", () => ({ saveBlob: vi.fn() }));

const originalPdfSupport = Object.getOwnPropertyDescriptor(
  navigator,
  "pdfViewerEnabled",
);
const create = vi.fn(() => "blob:fictional-preview");
const revoke = vi.fn();
const show = (enabled: boolean) =>
  Object.defineProperty(navigator, "pdfViewerEnabled", {
    configurable: true,
    value: enabled,
  });

beforeEach(async () => {
  await i18n.changeLanguage("en");
  show(true);
  vi.stubGlobal(
    "URL",
    class PreviewURL extends URL {
      static createObjectURL = create;
      static revokeObjectURL = revoke;
    },
  );
});

afterEach(() => {
  cleanup();
  if (originalPdfSupport)
    Object.defineProperty(navigator, "pdfViewerEnabled", originalPdfSupport);
  else Reflect.deleteProperty(navigator, "pdfViewerEnabled");
  vi.unstubAllGlobals();
  vi.clearAllMocks();
});

/** Node's standards-compliant Blob provides text and slice support to jsdom. */
function bytes(text: string, type: string) {
  return new NativeBlob([text], { type }) as unknown as Blob;
}

function view(read: (signal: AbortSignal) => Promise<Blob>, allowed = true) {
  return (
    <FilePreviewDialog
      name="Fictional handout.pdf"
      mime="application/pdf"
      version={2}
      allowed={allowed}
      onClose={() => {}}
      read={read}
    />
  );
}

it("opens a wide native PDF viewer using typed bytes and revokes its URL on access loss", async () => {
  const blob = bytes("%PDF-1.4", "application/pdf; charset=binary");
  const read = vi.fn().mockResolvedValue(blob);
  const { rerender } = render(view(read));

  const iframe = await screen.findByTitle("Fictional handout.pdf");
  expect(screen.getByRole("dialog")).toHaveAttribute("data-wide", "true");
  expect(screen.getByText(/PDF .* Version 2/)).toBeVisible();
  expect(iframe).toHaveAttribute("src", "blob:fictional-preview");
  expect(iframe).not.toHaveAttribute("sandbox");
  expect(create).toHaveBeenCalledWith(
    expect.objectContaining({ type: "application/pdf", size: blob.size }),
  );

  rerender(view(read, false));
  expect(iframe).not.toBeInTheDocument();
  expect(revoke).toHaveBeenCalledWith("blob:fictional-preview");
});

it.each([
  ["a mismatching active MIME", "<html>Fictional text</html>", "text/html"],
  [
    "a mismatching PDF header",
    "<html>Fictional text</html>",
    "application/pdf",
  ],
])("does not create an object URL for %s", async (_case, input, mime) => {
  render(view(vi.fn().mockResolvedValue(bytes(input, mime))));
  expect(await screen.findByText(/secure download/)).toBeVisible();
  expect(screen.queryByTitle("Fictional handout.pdf")).toBeNull();
  expect(create).not.toHaveBeenCalled();
});

it("offers a freshly authorized download when the browser lacks a PDF viewer", async () => {
  show(false);
  const blob = bytes("%PDF-1.4", "application/pdf");
  const read = vi.fn().mockResolvedValue(blob);
  render(view(read));

  expect(
    await screen.findByText(/does not support embedded PDFs/),
  ).toBeVisible();
  expect(create).not.toHaveBeenCalled();
  await userEvent.click(screen.getByRole("button", { name: "Download" }));
  expect(read).toHaveBeenCalledTimes(2);
  expect(saveBlob).toHaveBeenCalledWith(blob, "Fictional handout.pdf");
});

it("recognizes MIME candidates without offering Office or active web formats", () => {
  expect(previewMimeFromName("Course notes.PDF")).toBe("application/pdf");
  expect(previewMimeFromName("Exercises.txt")).toBe("text/plain");
  expect(previewMimeFromName("Template.docx")).toBeUndefined();
  expect(previewMimeFromName("Diagram.svg")).toBeUndefined();
});

it("renders only a bounded literal excerpt for text files", async () => {
  const beginning = '<img src="fictional" alt="authored text">';
  const read = vi
    .fn()
    .mockResolvedValue(
      bytes(
        beginning + "a".repeat(128 * 1024) + "End of fixture",
        "text/plain",
      ),
    );
  render(
    <FilePreviewDialog
      name="Fictional instructions.txt"
      mime="text/plain"
      allowed
      onClose={() => {}}
      read={read}
    />,
  );
  const excerpt = await screen.findByLabelText("Fictional instructions.txt");
  expect(excerpt.textContent?.startsWith(beginning)).toBe(true);
  expect(excerpt.textContent).toHaveLength(128 * 1024);
  expect(screen.queryByRole("img", { name: "authored text" })).toBeNull();
  expect(screen.getByText(/beginning of the file/)).toBeVisible();
  expect(create).not.toHaveBeenCalled();
});
