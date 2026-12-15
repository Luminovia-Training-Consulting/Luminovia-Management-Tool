import { nativeWorkerEnabled, nativeService, storageOnly } from "./native.ts";

const compatibility = storageOnly ? undefined : await import("./rpc-client-legacy.ts");

// Pin each worker at boot. Native workers never read a service key and
// cannot fall back to a privileged database call after a socket failure.
export function serviceRpc(
  family: "entry" | "integration" | "launch",
  env: (name: string) => string | undefined = (name) => Deno.env.get(name),
) {
  const native = nativeWorkerEnabled(family);
  const client = native ? null : compatibility?.serviceClient(env);
  if (!native && !client) return null;
  return (name: string, args: Record<string, unknown>) =>
    nativeService(family, name, args, () => {
      if (!client) throw new Error("service unavailable");
      return client.rpc(name, args);
    });
}
