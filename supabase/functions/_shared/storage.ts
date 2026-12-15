import { StorageClient } from "npm:@supabase/storage-js@2.119.0";
import { gateway, gatewayHeaders } from "./gateway.ts";

export function storageClient(url: string, key: string) {
  const target = gateway(url, "storage");
  return new StorageClient(
    target.url,
    gatewayHeaders(key),
    target.fetch,
  );
}
