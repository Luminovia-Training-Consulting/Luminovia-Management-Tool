import { spawn } from "node:child_process";
import { once } from "node:events";
import { pipeline } from "node:stream/promises";

/** Extract a verified revision into an owned directory without a second on-disk copy. */
export async function extractGitArchive(repository, revision, destination) {
  const limits = { timeout: 30_000, killSignal: "SIGKILL" };
  const archive = spawn("git", ["archive", "--format=tar", revision], {
    ...limits,
    cwd: repository,
    stdio: ["ignore", "pipe", "ignore"],
  });
  // Read through the archive end markers so Git can finish writing its padding.
  const extract = spawn("tar", ["-ixf", "-", "-C", destination], {
    ...limits,
    stdio: ["pipe", "ignore", "ignore"],
  });
  async function checkExit(child, errorMessage) {
    const [code] = await once(child, "close");
    if (code !== 0) throw new Error(errorMessage);
  }
  const work = [
    checkExit(archive, "Could not archive the selected Git revision."),
    checkExit(extract, "Could not extract the selected Git revision."),
    pipeline(archive.stdout, extract.stdin),
  ];
  try {
    await Promise.all(work);
  } catch (error) {
    archive.kill("SIGKILL");
    extract.kill("SIGKILL");
    await Promise.allSettled(work);
    throw error;
  }
}
