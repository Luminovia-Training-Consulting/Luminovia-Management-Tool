/** Exercise framing, completeness, timeouts and freshness without network services. */
import assert from "node:assert/strict";
import { scanWithClamAv } from "./clamav.ts";

const encode = (text: string) => new TextEncoder().encode(text);
const bytes = encode("Fictional file");

/** Match clamd's UTC ctime layout and allow stale fixture dates. */
function version(at = Date.now()) {
  const [day, number, month, year, time] = new Date(at).toUTCString().split(
    " ",
  );
  return "ClamAV 1.4.3/12345/" + day.slice(0, 3) + " " + month + " " +
    String(Number(number)).padStart(2, " ") + " " + time + " " + year;
}

/** A disposable protocol peer that can split both reads and writes. */
function connection(replies: Uint8Array[], writeLimit = Infinity) {
  const writes: Uint8Array[] = [];
  let closed = false;
  return {
    writes,
    async read(buffer: Uint8Array) {
      const reply = replies.shift();
      if (!reply) return null;
      const length = Math.min(reply.length, buffer.length);
      buffer.set(reply.subarray(0, length));
      if (length < reply.length) replies.unshift(reply.subarray(length));
      return length;
    },
    async write(buffer: Uint8Array) {
      const written = buffer.slice(0, writeLimit);
      writes.push(written);
      return written.length;
    },
    close() {
      closed = true;
    },
    get closed() {
      return closed;
    },
  };
}

Deno.test("verified clean and rejected verdicts bind to the exact framed bytes", async () => {
  for (
    const [result, clean] of [["OK", true], ["Fixture FOUND", false]] as const
  ) {
    const expected = version();
    const versionSocket = connection([encode(expected), encode("\0")], 3);
    const scanSocket = connection(
      [encode("stream: "), encode(result), encode("\0")],
      4,
    );
    const sockets = [versionSocket, scanSocket];
    assert.deepEqual(
      await scanWithClamAv(bytes, "private-scanner", 3310, {
        connect: () => Promise.resolve(sockets.shift()!),
      }),
      { clean, version: expected },
    );
    assert.deepEqual(
      versionSocket.writes.flatMap((chunk) => [...chunk]),
      [...encode("zVERSION\0")],
    );
    assert.deepEqual(scanSocket.writes.flatMap((chunk) => [...chunk]), [
      ...encode("zINSTREAM\0"),
      0,
      0,
      0,
      bytes.length,
      ...bytes,
      0,
      0,
      0,
      0,
    ]);
    assert.ok(versionSocket.closed && scanSocket.closed);
  }
});

Deno.test("stream framing crosses a 64 KiB boundary without changing content", async () => {
  const payload = new Uint8Array(64 * 1024 + 3);
  payload.fill(17, 0, 64 * 1024);
  payload.set([51, 52, 53], 64 * 1024);
  const scanSocket = connection([encode("stream: OK\0")]);
  const sockets = [connection([encode(version() + "\0")]), scanSocket];
  await scanWithClamAv(payload, "private-scanner", 3310, {
    connect: () => Promise.resolve(sockets.shift()!),
  });
  assert.deepEqual(scanSocket.writes, [
    encode("zINSTREAM\0"),
    new Uint8Array([0, 1, 0, 0]),
    payload.subarray(0, 64 * 1024),
    new Uint8Array([0, 0, 0, 3]),
    new Uint8Array([51, 52, 53]),
    new Uint8Array(4),
  ]);
});

Deno.test("unsupported, truncated or oversized replies cannot authorize promotion", async () => {
  for (
    const reply of [
      "stream: OK",
      "stream: OK\n",
      "stream: OK\0extra",
      "stream: " + "x".repeat(4096),
      "stream: INSTREAM size limit exceeded. ERROR\0",
    ]
  ) {
    const versionSocket = connection([encode(version() + "\0")]);
    const scanSocket = connection([encode(reply)]);
    const sockets = [versionSocket, scanSocket];
    await assert.rejects(
      scanWithClamAv(bytes, "private-scanner", 3310, {
        connect: () => Promise.resolve(sockets.shift()!),
      }),
      /scanner_(protocol|unavailable_or_limit)/,
    );
    assert.ok(versionSocket.closed && scanSocket.closed);
  }
});

Deno.test("stale, future and malformed signatures are rejected before sending a file", async () => {
  for (
    const reply of [
      version(Date.now() - 15 * 86400000),
      version(Date.now() + 2 * 86400000),
      "ClamAV 1.4.3/12345/invalid date",
    ]
  ) {
    const versionSocket = connection([encode(reply + "\0")]);
    let connects = 0;
    await assert.rejects(
      scanWithClamAv(bytes, "private-scanner", 3310, {
        connect: () => {
          ++connects;
          return Promise.resolve(versionSocket);
        },
      }),
      /scanner_(definitions_stale|version)/,
    );
    assert.equal(connects, 1);
    assert.ok(versionSocket.closed);
  }
});

Deno.test("the private scanner deadline bounds connection setup and closes a late socket", async () => {
  const pending = Promise.withResolvers<ReturnType<typeof connection>>();
  let signal: AbortSignal | undefined;
  await assert.rejects(
    scanWithClamAv(bytes, "private-scanner", 3310, {
      timeoutMs: 15,
      connect: (options) => {
        signal = options.signal;
        return pending.promise;
      },
    }),
    /scanner_timeout/,
  );
  assert.equal(signal?.aborted, true);
  const late = connection([]);
  pending.resolve(late);
  await pending.promise;
  assert.ok(late.closed);
  assert.equal(late.writes.length, 0);
});

Deno.test("the private scanner closes a stalled connection without a verdict", async () => {
  const pendingRead = Promise.withResolvers<number | null>();
  const versionSocket = connection([encode(version() + "\0")]);
  const scanSocket = {
    ...connection([]),
    read: () => pendingRead.promise,
    close: () => pendingRead.resolve(null),
  };
  const sockets = [versionSocket, scanSocket];
  await assert.rejects(
    scanWithClamAv(bytes, "private-scanner", 3310, {
      timeoutMs: 20,
      connect: () => Promise.resolve(sockets.shift()!),
    }),
    /scanner_timeout/,
  );
  assert.equal(await pendingRead.promise, null);
});
