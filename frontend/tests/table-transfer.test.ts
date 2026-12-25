import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { downloadTable } from '../app/lib/table-transfer'
import { readSpreadsheetCsv } from '../shared/operations/table-csv'

const session = { user: { id: 'actor-1' }, access_token: 'tok-table' } as Session

describe('table-transfer downloadTable CSV export', () => {
  afterEach(() => {
    vi.unstubAllGlobals()
    vi.useRealTimers()
  })

  it('exports header and all data rows with UTF-8 BOM, semicolon delimiter, RFC-4180 quoting, and formula neutralization', async () => {
    const click = vi.fn()
    const append = vi.fn()
    const remove = vi.fn()
    const anchor = { download: '', rel: '', href: '', click, remove }
    const createObjectURL = vi.fn(() => 'blob:table-csv')
    const revokeObjectURL = vi.fn()
    vi.useFakeTimers()
    vi.stubGlobal('document', {
      createElement: vi.fn(() => anchor),
      body: { append },
    })
    const originalCreate = URL.createObjectURL
    const originalRevoke = URL.revokeObjectURL
    URL.createObjectURL = createObjectURL
    URL.revokeObjectURL = revokeObjectURL
    try {
      const client = {
        auth: { getSession: vi.fn(async () => ({ data: { session }, error: null })) },
      } as unknown as SupabaseClient
      const ctx = {
        client,
        session,
        permissions: [],
        signal: new AbortController().signal,
      }
      const headers = ['name', 'notes', 'formula']
      const rows = [
        ['Alice; Admin', 'Said "hi"', '=SUM(A1)'],
        ['Bob', 'Line 1\nLine 2', 'ok'],
      ]
      await downloadTable(ctx, 'pending-export', headers, 'csv', rows)

      expect(anchor.download).toBe('pending-export.csv')
      const blob = (createObjectURL.mock.calls as unknown as Array<[Blob]>)[0]?.[0]
      expect(blob).toBeInstanceOf(Blob)
      expect(blob?.type).toBe('text/csv;charset=utf-8')
      const bytes = new Uint8Array(await (blob as Blob).arrayBuffer())
      expect(Array.from(bytes.slice(0, 3))).toEqual([0xef, 0xbb, 0xbf])
      const text = new TextDecoder('utf-8', { ignoreBOM: true }).decode(bytes)
      expect(text).toBe(
        '\uFEFFname;notes;formula\r\n"Alice; Admin";"Said ""hi""";\'=SUM(A1)\r\nBob;"Line 1\nLine 2";ok\r\n',
      )

      const file = new File([bytes], 'pending-export.csv', { type: 'text/csv;charset=utf-8' })
      const parsed = await readSpreadsheetCsv(file, headers)
      expect(parsed).toEqual([
        { rowNumber: 2, columns: ['Alice; Admin', 'Said "hi"', "'=SUM(A1)"] },
        { rowNumber: 3, columns: ['Bob', 'Line 1\nLine 2', 'ok'] },
      ])
      vi.runAllTimers()
      expect(revokeObjectURL).toHaveBeenCalledWith('blob:table-csv')
    } finally {
      URL.createObjectURL = originalCreate
      URL.revokeObjectURL = originalRevoke
    }
  })
})
