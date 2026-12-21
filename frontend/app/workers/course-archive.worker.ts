import { inspectPackages } from '../lib/exchange-inspect'
self.onmessage = async ({ data }: MessageEvent<File[]>) => {
  const result = await inspectPackages(data)
  self.postMessage(result)
}
