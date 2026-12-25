function bytesToUuidV4(bytes: Uint8Array): string {
  bytes[6] = ((bytes[6] ?? 0) & 0x0f) | 0x40
  bytes[8] = ((bytes[8] ?? 0) & 0x3f) | 0x80
  let hex = ''
  for (let i = 0; i < 16; i += 1) {
    hex += (bytes[i] ?? 0).toString(16).padStart(2, '0')
  }
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20, 32)}`
}

export function safeRandomUuid(): string {
  const cryptoApi = globalThis.crypto
  if (cryptoApi && typeof cryptoApi.randomUUID === 'function') {
    return cryptoApi.randomUUID()
  }
  if (cryptoApi && typeof cryptoApi.getRandomValues === 'function') {
    const bytes = new Uint8Array(16)
    cryptoApi.getRandomValues(bytes)
    return bytesToUuidV4(bytes)
  }
  const bytes = new Uint8Array(16)
  let seed = Date.now()
  for (let i = 0; i < 16; i += 1) {
    const value = Math.floor(Math.random() * 256)
    bytes[i] = (value ^ (seed & 0xff)) & 0xff
    seed = Math.floor(seed / 256) || Math.floor(Math.random() * 0xffff)
  }
  return bytesToUuidV4(bytes)
}
