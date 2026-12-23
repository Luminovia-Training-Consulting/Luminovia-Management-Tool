import { describe, expect, it, vi } from 'vitest'
import { buildCsv, csvCell, downloadCsv } from '../app/lib/csv-export'

describe('csv-export', () => {
  it('converts null and undefined to empty cells', () => {
    expect(csvCell(null)).toBe('')
    expect(csvCell(undefined)).toBe('')
  })

  it('quotes cells containing quotes, semicolons, or line breaks according to RFC-4180', () => {
    expect(csvCell('a;b')).toBe('"a;b"')
    expect(csvCell('a"b')).toBe('"a""b"')
    expect(csvCell('line1\nline2')).toBe('"line1\nline2"')
    expect(csvCell('line1\r\nline2')).toBe('"line1\r\nline2"')
    expect(csvCell('plain')).toBe('plain')
  })

  it('neutralizes spreadsheet formula injection prefixes on strings', () => {
    expect(csvCell('=SUM(A1)')).toBe("'=SUM(A1)")
    expect(csvCell('+1')).toBe("'+1")
    expect(csvCell('-2')).toBe("'-2")
    expect(csvCell('@cmd')).toBe("'@cmd")
    expect(csvCell('\tfoo')).toBe("'\tfoo")
    expect(csvCell('\rbar')).toBe('"\'\rbar"')
    expect(csvCell('=SUM(A1);B1')).toBe('"\'=SUM(A1);B1"')
  })

  it('keeps finite numbers unprefixed and handles non-finite numbers and dates', () => {
    expect(csvCell(42)).toBe('42')
    expect(csvCell(-2)).toBe('-2')
    expect(csvCell(Number.NaN)).toBe('')
    expect(csvCell(Number.POSITIVE_INFINITY)).toBe('')
    expect(csvCell(true)).toBe('true')
    expect(csvCell(new Date('2026-05-01T10:00:00.000Z'))).toBe('2026-05-01T10:00:00.000Z')
    expect(csvCell(new Date('invalid'))).toBe('')
  })

  it('builds UTF-8 BOM CSV with semicolon delimiters and CRLF line endings', () => {
    const csv = buildCsv(
      ['Titel', 'Notiz', 'Wert'],
      [
        ['Kurs A; Basis', 'Mit "Anführung"', 10],
        ['=SUM(A1)', null, 'Zeile 1\nZeile 2'],
      ],
    )
    expect(csv).toBe(
      '\uFEFFTitel;Notiz;Wert\r\n"Kurs A; Basis";"Mit ""Anführung""";10\r\n\'=SUM(A1);;"Zeile 1\nZeile 2"',
    )
  })

  it('triggers download with UTF-8 CSV blob and normalized filename', async () => {
    const click = vi.fn()
    const append = vi.fn()
    const remove = vi.fn()
    const createdAnchor = { download: '', rel: '', href: '', click, remove }
    const createObjectURL = vi.fn(() => 'blob:mock-csv')
    const revokeObjectURL = vi.fn()
    vi.useFakeTimers()
    vi.stubGlobal('document', {
      createElement: vi.fn(() => createdAnchor),
      body: { append },
    })
    const originalCreate = URL.createObjectURL
    const originalRevoke = URL.revokeObjectURL
    URL.createObjectURL = createObjectURL
    URL.revokeObjectURL = revokeObjectURL
    try {
      downloadCsv('export-test', ['Spalte'], [['=1+1']])
      expect(createdAnchor.download).toBe('export-test.csv')
      expect(createdAnchor.rel).toBe('noopener')
      expect(click).toHaveBeenCalledOnce()
      expect(append).toHaveBeenCalledWith(createdAnchor)
      expect(remove).toHaveBeenCalledOnce()
      const calls = createObjectURL.mock.calls as unknown as Array<[Blob]>
      const blob = calls[0]?.[0]
      expect(blob).toBeInstanceOf(Blob)
      expect(blob?.type).toBe('text/csv;charset=utf-8')
      const bytes = new Uint8Array(await (blob as Blob).arrayBuffer())
      expect(Array.from(bytes.slice(0, 3))).toEqual([0xef, 0xbb, 0xbf])
      expect(new TextDecoder('utf-8', { ignoreBOM: true }).decode(bytes)).toBe("\uFEFFSpalte\r\n'=1+1")
      vi.runAllTimers()
      expect(revokeObjectURL).toHaveBeenCalledWith('blob:mock-csv')
    } finally {
      URL.createObjectURL = originalCreate
      URL.revokeObjectURL = originalRevoke
      vi.unstubAllGlobals()
      vi.useRealTimers()
    }
  })
})
