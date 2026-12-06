/** Verify bounded upload bytes using an operator-configured private clamd socket. */
import { MAX_FILE_SIZE } from "./validation.ts";

const encoder = new TextEncoder();
const maxResponseBytes = 4096;
const maxSignatureAgeMs = 14 * 24 * 60 * 60 * 1000;
const signatureDate =
  /^[A-Z][a-z]{2} [A-Z][a-z]{2} [ 0-9][0-9] [0-9]{2}:[0-9]{2}:[0-9]{2} [0-9]{4}$/;

type ScannerConnection = Pick<Deno.Conn, "read" | "write" | "close">;

/** Replacement boundaries are used only by the isolated transport tests. */
type ScannerDependencies = {
  connect?: (options: Deno.ConnectOptions) => Promise<ScannerConnection>;
  timeoutMs?: number;
};

/** A malformed or stale signature receipt cannot authorize promotion. */
function verifiedVersion(value: string) {
  const [engine, revision, date, extra] = value.split("/");
  if (
    !/^ClamAV [0-9]+\.[0-9]+\.[0-9]+(?:[-+][A-Za-z0-9.-]+)?$/.test(engine) ||
    !/^[1-9][0-9]*$/.test(revision ?? "") || !signatureDate.test(date ?? "") ||
    extra !== undefined
  ) throw new Error("scanner_version");

  // The supported private daemon reports its ctime signature date in UTC.
  const age = Date.now() - Date.parse(date + " UTC");
  if (!Number.isFinite(age) || age > maxSignatureAgeMs || age < -86400000) {
    throw new Error("scanner_definitions_stale");
  }
  return value;
}

/** Write a complete frame even if the socket accepts a partial write. */
async function writeAll(connection: ScannerConnection, bytes: Uint8Array) {
  let offset = 0;
  while (offset < bytes.length) {
    const written = await connection.write(bytes.subarray(offset));
    if (written <= 0 || written > bytes.length - offset) {
      throw new Error("scanner_write");
    }
    offset += written;
  }
}

/** Accept a complete NUL-terminated reply within the fixed byte budget. */
async function readReply(connection: ScannerConnection) {
  const buffer = new Uint8Array(maxResponseBytes);
  let length = 0;
  while (length < buffer.length) {
    const count = await connection.read(buffer.subarray(length));
    if (!count) break;
    const end = buffer.subarray(length, length + count).indexOf(0);
    if (end !== -1) {
      if (end + 1 !== count) throw new Error("scanner_protocol");
      return new TextDecoder("utf-8", { fatal: true }).decode(
        buffer.subarray(0, length + end),
      );
    }
    length += count;
  }
  throw new Error("scanner_protocol");
}

/** Close both live connections and late connections after a bounded exchange. */
async function withConnection<T>(
  hostname: string,
  port: number,
  timeoutMs: number,
  connect: (options: Deno.ConnectOptions) => Promise<ScannerConnection>,
  exchange: (connection: ScannerConnection) => Promise<T>,
) {
  const controller = new AbortController();
  let connection: ScannerConnection | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const deadline = new Promise<never>((_, reject) => {
    timer = setTimeout(() => {
      reject(new Error("scanner_timeout"));
      controller.abort();
    }, timeoutMs);
  });
  const operation = async () => {
    const socket = await connect({ hostname, port, signal: controller.signal });
    if (controller.signal.aborted) {
      socket.close();
      throw new Error("scanner_timeout");
    }
    connection = socket;
    return await exchange(socket);
  };
  try {
    return await Promise.race([deadline, operation()]);
  } finally {
    clearTimeout(timer);
    try {
      connection?.close();
    } catch { /* The remote daemon may already have closed the socket. */ }
  }
}

/** Read the daemon's signature version, then stream the exact quarantined bytes. */
export async function scanWithClamAv(
  bytes: Uint8Array,
  hostname: string,
  port: number,
  { connect = Deno.connect, timeoutMs = 30000 }: ScannerDependencies = {},
): Promise<{ clean: boolean; version: string }> {
  if (!bytes.length || bytes.length > MAX_FILE_SIZE) {
    throw new Error("scanner_size");
  }
  const version = await withConnection(
    hostname,
    port,
    Math.min(timeoutMs, 3000),
    connect,
    async (connection) => {
      await writeAll(connection, encoder.encode("zVERSION\0"));
      return verifiedVersion(await readReply(connection));
    },
  );
  return await withConnection(
    hostname,
    port,
    timeoutMs,
    connect,
    async (connection) => {
      const chunkSize = 64 * 1024;
      const prefix = new Uint8Array(4);
      const header = new DataView(prefix.buffer);
      await writeAll(connection, encoder.encode("zINSTREAM\0"));
      for (let offset = 0; offset < bytes.length; offset += chunkSize) {
        const chunk = bytes.subarray(offset, offset + chunkSize);
        header.setUint32(0, chunk.length, false);
        await writeAll(connection, prefix);
        await writeAll(connection, chunk);
      }
      header.setUint32(0, 0, false);
      await writeAll(connection, prefix);

      const reply = await readReply(connection);
      if (reply === "stream: OK") return { clean: true, version };
      if (/^stream: [^\u0000-\u001f\u007f]+ FOUND$/.test(reply)) {
        return { clean: false, version };
      }
      throw new Error("scanner_unavailable_or_limit");
    },
  );
}
