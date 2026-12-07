/** Share one documented operation without keeping search text or request data in a URL. */
export const httpMethods = [
  "get",
  "post",
  "put",
  "patch",
  "delete",
  "head",
  "options",
  "trace",
] as const;
export type HttpMethod = (typeof httpMethods)[number];
const methods: ReadonlySet<string> = new Set(httpMethods);

export function isHttpMethod(value: string): value is HttpMethod {
  return methods.has(value);
}

type OperationLocation = { method: HttpMethod; path: string };

/** Treat links as documentation selectors. They never supply a backend or a request. */
export function readOperationLink(
  value: string | null,
): OperationLocation | null {
  const parsed = value?.match(/^([A-Z]+) (\/(?!\/)[A-Za-z0-9_{}./-]{1,199})$/);
  if (!parsed) return null;
  const [, verb, path] = parsed;
  const method = verb.toLowerCase();
  return isHttpMethod(method) ? { method, path } : null;
}

export function operationSearch({ method, path }: OperationLocation): string {
  return `?${new URLSearchParams({ operation: `${method.toUpperCase()} ${path}` })}`;
}
