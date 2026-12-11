/** @vitest-environment node */
import { BlobReader, TextWriter, ZipReader } from "@zip.js/zip.js";
import { beforeEach, expect, it, vi } from "vitest";
import { saveBlob } from "../../lib/blob-download";
import { downloadFileSelection } from "./file-batch-download";

vi.mock("../../lib/blob-download", () => ({ saveBlob: vi.fn() }));

beforeEach(() => vi.mocked(saveBlob).mockClear());

it("creates one readable ZIP with safe unique entries and the exact returned bytes", async () => {
  await downloadFileSelection(
    [
      {
        name: "../../Unterricht.txt",
        read: async () => new Blob(["first version"]),
      },
      {
        name: "..\\unterricht.txt",
        read: async () => new Blob(["second version"]),
      },
      { name: "..", read: async () => new Blob(["third version"]) },
      {
        name: "Unterricht (3).txt",
        read: async () => new Blob(["fourth version"]),
      },
      { name: "Unterricht.txt", read: async () => new Blob(["fifth version"]) },
      { name: "AUX.txt", read: async () => new Blob(["sixth version"]) },
    ],
    new AbortController().signal,
    () => undefined,
  );

  expect(saveBlob).toHaveBeenCalledExactlyOnceWith(
    expect.any(Blob),
    "Luminovia.zip",
  );
  const zip = new ZipReader(
    new BlobReader(vi.mocked(saveBlob).mock.calls[0][0]),
  );
  try {
    const entries = await zip.getEntries();
    expect(entries.map((entry) => entry.filename)).toEqual([
      "Unterricht.txt",
      "unterricht (2).txt",
      "file",
      "Unterricht (3).txt",
      "Unterricht (4).txt",
      "_AUX.txt",
    ]);
    expect(
      await Promise.all(
        entries.map((entry) =>
          entry.directory ? null : entry.getData(new TextWriter()),
        ),
      ),
    ).toEqual([
      "first version",
      "second version",
      "third version",
      "fourth version",
      "fifth version",
      "sixth version",
    ]);
  } finally {
    await zip.close();
  }
});

it("saves no archive when a protected read fails or the session changes before saving", async () => {
  const files = [
    { name: "a.txt", read: async () => new Blob(["available"]) },
    {
      name: "b.txt",
      read: async () => {
        throw new Error("access_denied");
      },
    },
  ];
  const signal = new AbortController().signal;
  await expect(
    downloadFileSelection(files, signal, () => undefined),
  ).rejects.toThrow("access_denied");

  const checkSession = vi
    .fn()
    .mockResolvedValueOnce(undefined)
    .mockRejectedValueOnce(new Error("account_changed"));
  await expect(
    downloadFileSelection(files.slice(0, 1), signal, checkSession),
  ).rejects.toThrow("account_changed");
  expect(saveBlob).not.toHaveBeenCalled();
});
