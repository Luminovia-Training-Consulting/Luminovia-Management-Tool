import { describe, expect, it } from 'vitest'
import { exchangeError } from '../app/lib/exchange-errors'
import { courseJsonFailure } from '../shared/courses/course-json-context'

function diagnose(error: Error, status?: number) {
  try {
    courseJsonFailure(error, { step: 'upload', material: 2, status })
  } catch (reason) {
    return exchangeError(reason)
  }
}

describe('course import transfer diagnostics', () => {
  it('reports the HTTP status when the file service is unavailable', () => {
    const result = diagnose(Object.assign(new Error('transfer failed'), { code: 'TRANSFER_FAILED' }), 503)
    expect(result).toMatchObject({ code: 'HTTP_503', status: 503, material: 2 })
    expect(result?.message).toContain('vorübergehend')
  })

  it('distinguishes a timeout from a disconnected transfer', () => {
    const timeout = diagnose(Object.assign(new Error('timeout'), { transport: 'timeout' }))
    const network = diagnose(Object.assign(new Error('network'), { transport: 'network' }))
    expect(timeout?.code).toBe('TRANSFER_TIMEOUT')
    expect(network?.code).toBe('TRANSFER_NETWORK')
    expect(timeout?.message).toContain('Zeitlimit')
    expect(network?.message).toContain('Verbindung')
  })
})
