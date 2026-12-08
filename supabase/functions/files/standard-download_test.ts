/** Use fictional Storage streams to exercise exact bytes and stable download status. */
import { sha256FileHex } from "../_shared/file-bytes.ts";
import { standardDownloadBytes } from "./standard-download.ts";
import { MAX_FILE_SIZE } from "./validation.ts";

const original = new TextEncoder().encode("checked file");
const version = {
  object_path: "fictional/document/version",
  size_bytes: original.byteLength,
  sha256: await sha256FileHex(original),
};

function assert(value: unknown, detail: string): asserts value {
  if (!value) throw new Error(detail);
}

Deno.test("standard download matches its exact clean version and size-bounds legacy versions", async () => {
  for (const sha256 of [version.sha256, null]) {
    const result = await standardDownloadBytes(
      { ...version, sha256 },
      (path) => {
        assert(path === version.object_path, "wrong object path");
        return Promise.resolve({
          data: new Blob([original]).stream(),
          error: null,
        });
      },
    );
    assert(result.status === 200, "expected successful exact read");
    assert(
      new TextDecoder().decode(result.bytes) === "checked file",
      "wrong response bytes",
    );
  }
  for (const body of ["other object", "short"]) {
    const result = await standardDownloadBytes(
      version,
      () => Promise.resolve({ data: new Blob([body]).stream(), error: null }),
    );
    assert(
      result.status === 409 && result.error === "file_not_clean",
      "unverified file was released",
    );
  }
});

Deno.test("standard legacy download cancels Storage above the version's declared size", async () => {
  let cancelled = false;
  const stream = new ReadableStream<Uint8Array>({
    start(controller) {
      controller.enqueue(original);
      controller.enqueue(new Uint8Array([0]));
    },
    cancel() {
      cancelled = true;
    },
  });
  const result = await standardDownloadBytes(
    { ...version, sha256: null },
    () => Promise.resolve({ data: stream, error: null }),
  );
  assert(result.status === 409, "overlong legacy Storage read was accepted");
  assert(cancelled && !stream.locked, "oversized source was left running");
});

Deno.test("standard download distinguishes missing objects from transient failure", async () => {
  for (
    const [error, status] of [
      [{ status: 404 }, 404],
      [{ statusCode: "NoSuchKey" }, 404],
      [{ status: 503 }, 503],
    ] as const
  ) {
    const result = await standardDownloadBytes(
      version,
      () => Promise.resolve({ data: null, error }),
    );
    assert(result.status === status, "incorrect Storage error status");
  }
  const broken = new ReadableStream<Uint8Array>({
    pull(controller) {
      controller.error(new Error("fictional transport failure"));
    },
  });
  const result = await standardDownloadBytes(
    version,
    () => Promise.resolve({ data: broken, error: null }),
  );
  assert(result.status === 503, "failed transport was not marked unavailable");
});

Deno.test("invalid standard version metadata never opens a Storage stream", async () => {
  for (
    const invalid of [
      { ...version, size_bytes: MAX_FILE_SIZE + 1 },
      { ...version, size_bytes: 0.5 },
      { ...version, sha256: "invalid" },
    ]
  ) {
    let requested = false;
    const result = await standardDownloadBytes(invalid, () => {
      requested = true;
      return Promise.resolve({ data: null, error: null });
    });
    assert(
      result.status === 409 && !requested,
      "Storage was opened for invalid metadata",
    );
  }
});
