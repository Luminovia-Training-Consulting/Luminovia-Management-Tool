import { inspectPackages, type ReadResult } from './exchange-inspect'

// Large archives never need a round trip or a server-side extraction directory.
// Termination also stops CPU-intensive decompression after leaving this page.
export async function inspectInBrowser(files: File[], signal: AbortSignal): Promise<ReadResult> {
  signal.throwIfAborted()
  if (typeof Worker === 'undefined') return inspectPackages(files, signal)
  let worker: Worker
  try {
    worker = new Worker(new URL('../workers/course-archive.worker.ts', import.meta.url), { type: 'module' })
  } catch {
    return inspectPackages(files, signal)
  }
  try {
    return await new Promise<ReadResult>((resolve, reject) => {
      const cancel = () => reject(signal.reason)
      signal.addEventListener('abort', cancel, { once: true })
      worker.onmessage = (event: MessageEvent<ReadResult>) => {
        signal.removeEventListener('abort', cancel)
        resolve(event.data)
      }
      worker.onerror = (event) => {
        event.preventDefault()
        signal.removeEventListener('abort', cancel)
        reject(new Error('archive_worker'))
      }
      worker.postMessage(files)
    })
  } catch {
    signal.throwIfAborted()
    return inspectPackages(files, signal)
  } finally {
    worker.terminate()
  }
}
