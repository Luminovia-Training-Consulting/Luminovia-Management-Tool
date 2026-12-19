import { saveBlob } from "../../lib/blob-download";
import { runtimeBrandFilenameStem } from "../branding/runtime-brand";

/** Use flat, unique ZIP entry names independent of user-supplied path text. */
function uniqueZipFilename(
  name: string,
  used: Set<string>,
  suffixes: Map<string, number>,
) {
  const basename = (name.split(/[/\\]/).pop() ?? "").normalize("NFC");
  const safe = Array.from(basename, (character) =>
    character.charCodeAt(0) < 32 || /[<>:"|?*\u007f]/.test(character)
      ? "_"
      : character,
  )
    .join("")
    .trim()
    .replace(/[. ]+$/, "");
  const reserved = /^(?:CON|PRN|AUX|NUL|COM[1-9¹²³]|LPT[1-9¹²³])(?:\.|$)/i;
  const filename = reserved.test(safe) ? `_${safe}` : safe || "file";
  const key = filename.toLowerCase();
  if (!used.has(key)) {
    used.add(key);
    return filename;
  }
  const dot = filename.lastIndexOf(".");
  const stem = dot > 0 ? filename.slice(0, dot) : filename;
  const extension = dot > 0 ? filename.slice(dot) : "";
  let candidate = filename;
  let number = suffixes.get(key) ?? 2;
  while (used.has(candidate.toLowerCase()))
    candidate = `${stem} (${number++})${extension}`;
  suffixes.set(key, number);
  used.add(candidate.toLowerCase());
  return candidate;
}

/** Save exactly one archive after every authorized download has succeeded. */
export async function downloadFileSelection(
  files: readonly {
    name: string;
    read: (signal: AbortSignal) => Promise<Blob>;
  }[],
  signal: AbortSignal,
  assertSession: () => void | Promise<void>,
) {
  const { BlobReader, BlobWriter, ZipWriter } = await import("@zip.js/zip.js");
  const writer = new ZipWriter(new BlobWriter("application/zip"), {
    useWebWorkers: false,
    level: 0,
  });
  const used = new Set<string>();
  const suffixes = new Map<string, number>();
  signal.throwIfAborted();
  await assertSession();
  for (const file of files) {
    signal.throwIfAborted();
    const blob = await file.read(signal);
    signal.throwIfAborted();
    await writer.add(
      uniqueZipFilename(file.name, used, suffixes),
      new BlobReader(blob),
      {
        signal,
      },
    );
  }
  const archive = await writer.close();
  await assertSession();
  signal.throwIfAborted();
  const brandStem = runtimeBrandFilenameStem();
  saveBlob(archive, `${brandStem}.zip`);
}
