import { z } from "zod";

export function parseClientRequestId(value: unknown) {
  return z.uuid().safeParse(value).data?.toLowerCase();
}

export function clientRequestPath(requestId: string) {
  return `/client?${new URLSearchParams({ request: requestId })}`;
}
