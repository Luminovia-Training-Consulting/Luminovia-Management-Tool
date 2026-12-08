import { z } from "zod";

const requestIdSchema = z.uuid();

export function parseClientRequestId(value: unknown) {
  return requestIdSchema.safeParse(value).data?.toLowerCase();
}

export function clientRequestPath(requestId: string) {
  return `/client?${new URLSearchParams({ request: requestId })}`;
}
