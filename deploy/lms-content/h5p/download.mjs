/** Fetch pinned upstream archives within fixed limits. Archive verification remains with the build. */
import { setTimeout as delay } from "node:timers/promises";

const maxBytes = 8 * 1024 * 1024;
const retryDelays = [2_000, 5_000, 12_000];

async function readArchive(body) {
  if (!body) throw new Error("Upstream H5P package has no body");
  const reader = body.getReader();
  const chunks = [];
  let count = 0;
  try {
    for (;;) {
      const { value, done } = await reader.read();
      if (done) return Buffer.concat(chunks, count);
      count += value.byteLength;
      if (count > maxBytes)
        throw new RangeError("Upstream H5P package exceeds build bounds");
      chunks.push(value);
    }
  } finally {
    await reader.cancel().catch(() => {});
  }
}

export async function downloadOfficialPackage(
  library,
  { request = fetch, pause = delay } = {},
) {
  const url = `https://api.h5p.org/v1/content-types/${library}`;
  for (let attempt = 0; ; attempt++) {
    const wait = retryDelays[attempt];
    let status;
    try {
      const response = await request(url, {
        redirect: "error",
        signal: AbortSignal.timeout(30_000),
      });
      if (response.ok) return await readArchive(response.body);
      status = response.status;
      await response.body?.cancel().catch(() => {});
    } catch (error) {
      const interrupted =
        error instanceof TypeError ||
        (error instanceof DOMException &&
          ["AbortError", "TimeoutError"].includes(error.name));
      if (!interrupted || wait === undefined) throw error;
    }
    if (
      wait === undefined ||
      (status !== undefined && status !== 408 && status !== 429 && status < 500)
    )
      throw new Error(
        `Upstream H5P package ${library} is unavailable (HTTP ${status})`,
      );
    await pause(wait);
  }
}
