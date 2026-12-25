import { safeRandomUuid } from './random-uuid'

export type Attempt = { signature: string; key: string }

export function requestKey(
  payload: unknown,
  prior?: Attempt,
  generate: () => string = () => safeRandomUuid(),
): Attempt {
  const signature = JSON.stringify(payload)
  return prior?.signature === signature ? prior : { signature, key: generate() }
}

export function retries(generate: () => string = () => safeRandomUuid()) {
  let previous: Attempt | undefined
  return (payload: unknown) => {
    previous = requestKey(payload, previous, generate)
    return previous.key
  }
}

export type Retry = ReturnType<typeof retries>
