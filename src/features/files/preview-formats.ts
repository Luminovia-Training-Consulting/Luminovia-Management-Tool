/** Browser preview allowlist for already authorized file bytes. */
const formats = {
  "application/pdf": { kind: "pdf", label: "PDF" },
  "image/png": { kind: "image", label: "PNG" },
  "image/jpeg": { kind: "image", label: "JPEG" },
  "image/webp": { kind: "image", label: "WebP" },
  "text/plain": { kind: "text", label: "TXT" },
} as const;

const mimeByExtension = {
  pdf: "application/pdf",
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  webp: "image/webp",
  txt: "text/plain",
} as const;

/** Use a name only to offer a preview when the course share lacks MIME metadata. */
export function previewMimeFromName(name: string) {
  const extension = /\.([a-z0-9]+)$/i.exec(name.trim())?.[1].toLowerCase();
  return extension && Object.hasOwn(mimeByExtension, extension)
    ? mimeByExtension[extension as keyof typeof mimeByExtension]
    : undefined;
}

/** The gateway MIME must identify an allowlisted format. Generic and active types are download-only. */
export function previewFormat(mime: string) {
  const normalized = mime.split(";")[0].trim().toLowerCase();
  return Object.hasOwn(formats, normalized)
    ? formats[normalized as keyof typeof formats]
    : undefined;
}
