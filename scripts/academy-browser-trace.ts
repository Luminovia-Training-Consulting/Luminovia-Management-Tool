import { writeFileSync } from "node:fs";
type Trace = Record<string, string[]>;
type Chunk = {
  type: string;
  fileName: string;
  modules?: Record<string, { renderedLength: number }>;
};

/** Record rendered modules privately. The trace itself never enters the ZIP. */
export function recordAcademyBrowserModules(
  output: Record<string, Chunk>,
  tracePath: string,
) {
  const trace: Trace = {};
  for (const chunk of Object.values(output)) {
    if (chunk.type !== "chunk" || !chunk.modules) continue;
    trace[chunk.fileName] = Object.entries(chunk.modules)
      .filter(
        ([id, module]) =>
          id.includes("/node_modules/") && module.renderedLength > 0,
      )
      .map(([id]) => id);
  }
  writeFileSync(tracePath, JSON.stringify(trace), { mode: 0o600 });
}
