import type { RawArchiveWorkerMessage, ReadResult, WorkerReadPayload } from './exchange-inspect'

export const archiveWorkerTimeoutMs = 45_000

// Large archives never need a round trip or a server-side extraction directory.
// Termination also stops CPU-intensive decompression after leaving this page or on timeout.
export async function inspectInBrowser(
  files: File[],
  signal: AbortSignal,
  timeoutMs: number = archiveWorkerTimeoutMs,
): Promise<ReadResult> {
  signal.throwIfAborted()
  if (typeof Worker === 'undefined') {
    const { inspectPackages } = await import('./exchange-inspect')
    return inspectPackages(files, signal)
  }
  const worker = new Worker(new URL('../workers/course-archive.worker.ts', import.meta.url), {
    type: 'module',
  })
  try {
    return await new Promise<ReadResult>((resolve, reject) => {
      const cleanup = () => {
        clearTimeout(timer)
        signal.removeEventListener('abort', cancel)
      }
      const cancel = () => {
        cleanup()
        reject(signal.reason)
      }
      const timer = setTimeout(() => {
        cleanup()
        reject(new Error('archive_worker_timeout'))
      }, timeoutMs)
      signal.addEventListener('abort', cancel, { once: true })
      worker.onmessage = (event: MessageEvent<RawArchiveWorkerMessage | WorkerReadPayload | ReadResult>) => {
        cleanup()
        const data = event.data
        if ('kind' in data) {
          import('./exchange-inspect').then(
            ({ inspectRawArchiveMessage }) => inspectRawArchiveMessage(data, signal).then(resolve, reject),
            reject,
          )
        } else if ('result' in data) {
          import('./exchange-inspect').then(({ hydrateWorkerReadPayload }) => {
            resolve(hydrateWorkerReadPayload(data))
          }, reject)
        } else {
          resolve(data)
        }
      }
      worker.onerror = (event) => {
        event.preventDefault()
        cleanup()
        reject(new Error('archive_worker'))
      }
      worker.postMessage(files)
    })
  } finally {
    worker.terminate()
  }
}
