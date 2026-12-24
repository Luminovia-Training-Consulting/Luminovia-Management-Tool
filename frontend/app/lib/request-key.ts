export type Attempt = { signature: string; key: string }

export function requestKey(
  payload: unknown,
  prior?: Attempt,
  generate: () => string = () => crypto.randomUUID(),
): Attempt {
  const signature = JSON.stringify(payload)
  return prior?.signature === signature ? prior : { signature, key: generate() }
}

export function retries(generate: () => string = () => crypto.randomUUID()) {
  let previous: Attempt | undefined
  return (payload: unknown) => {
    previous = requestKey(payload, previous, generate)
    return previous.key
  }
}

export type Retry = ReturnType<typeof retries>
