const supported: Record<string, string[]> = {
  "application/pdf": ["pdf"],
  "image/png": ["png"],
  "image/jpeg": ["jpg", "jpeg"],
  "image/webp": ["webp"],
  "text/plain": ["txt"],
  "application/vnd.openxmlformats-officedocument.wordprocessingml.document": [
    "docx",
  ],
  "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet": ["xlsx"],
  "application/vnd.openxmlformats-officedocument.presentationml.presentation": [
    "pptx",
  ],
};

export function expectedMime(
  name: string,
  declared: string,
  format: "h5p" | "scorm" | null,
) {
  const extension = name.split(".").pop()?.toLowerCase() ?? "";
  if (format) {
    if (extension !== (format === "h5p" ? "h5p" : "zip")) return null;
    return [
        "",
        "application/zip",
        "application/x-zip-compressed",
        "application/octet-stream",
        ...(format === "h5p" ? ["application/x-h5p"] : []),
      ].includes(declared)
      ? "application/zip"
      : null;
  }
  const mime = Object.keys(supported).find((key) =>
    supported[key].includes(extension)
  );
  return mime && (!declared || declared === mime) ? mime : null;
}
