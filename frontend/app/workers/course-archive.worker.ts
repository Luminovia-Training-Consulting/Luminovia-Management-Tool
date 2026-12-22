import { exchangeError } from '../lib/exchange-errors'
import { inspectPackages, packWorkerReadPayload } from '../lib/exchange-inspect'

const workerScope = self as unknown as {
  onmessage: ((event: MessageEvent<File[]>) => Promise<void>) | null
  postMessage: (message: unknown, transfer?: Transferable[]) => void
}

workerScope.onmessage = async ({ data }: MessageEvent<File[]>) => {
  try {
    const result = await inspectPackages(data)
    const { payload, transfer } = packWorkerReadPayload(result)
    workerScope.postMessage(payload, transfer)
  } catch (error) {
    workerScope.postMessage({ result: { failure: exchangeError(error, 'read') } })
  }
}
