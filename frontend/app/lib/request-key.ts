export type Attempt = { signature: string; key: string }
export function requestKey(payload: unknown, prior?: Attempt) {
  const signature = JSON.stringify(payload)
  return prior?.signature === signature ? prior : { signature, key: crypto.randomUUID() }
}
