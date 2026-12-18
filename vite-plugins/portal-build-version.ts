/** Derive the release number from source history at build time, without network calls. */
import { execFileSync } from "node:child_process";

// Assign the last deployed main commit v30. The next main commit becomes v31.
const versionBase = "49bb50b094746e40838e6f17a8cfcf96097f3b8d";
const baseNumber = 30;

export function portalBuildVersion() {
  const git = (...args: string[]) =>
    execFileSync("git", args, {
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"],
      timeout: 4_000,
    }).trim();

  let revision: string | null = null;
  try {
    revision = git("rev-parse", "--short=8", "HEAD");
    if (git("rev-parse", "--is-shallow-repository") !== "false")
      return { number: null, revision };
    git("merge-base", "--is-ancestor", versionBase, "HEAD");
    return {
      number:
        baseNumber +
        Number(
          git("rev-list", "--first-parent", "--count", versionBase + "..HEAD"),
        ),
      revision,
    };
  } catch {
    // Source archives and older branches can still build. Show only the known SHA.
    return { number: null, revision };
  }
}
