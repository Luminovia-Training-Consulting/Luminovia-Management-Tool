import { describe, it, expect, vi } from 'vitest'
import { mergeResults, searchPortal, validSearch } from '../app/lib/portal-search'
import { asScopedRpc } from '../app/lib/order-request'
import { accessDenied } from '../app/lib/scoped-rpc'
const id = '7c680159-342a-4326-95d2-8f7658b7529e'
const term = { term: ' Test ', category: '' }
const cursor = { title: 'test', kind: 'files' as const, id }
const row = { ...cursor, detail: 'Details', url: '/files?q=private' }
const payload = { items: [row], has_more: false, next_cursor: null }
describe('Global discovery', () => {
  it('uses the exact Rust cursor and keeps private names out of file links', async () => {
    const rpc = vi.fn().mockResolvedValue(payload)
    const page = await searchPortal(rpc, term, cursor)
    expect(rpc).toHaveBeenCalledWith('unified_search', {
      p_query: 'Test',
      p_kind: '',
      p_limit: 40,
      p_after_title: 'test',
      p_after_kind: 'files',
      p_after_id: id,
    })
    expect(page.items[0]?.url).toBe('/files#document=' + id)
    expect(mergeResults(page.items, [{ ...row, title: 'Updated' }])).toEqual([{ ...row, title: 'Updated' }])
  })
  it('rejects invalid limits before making any calls, counting Unicode scalars like Rust', async () => {
    const rpc = vi.fn()
    for (const value of [' A ', '😄', '\0x', 'x'.repeat(101)])
      await expect(searchPortal(rpc, { term: value, category: '' })).rejects.toThrow('invalid_search')
    expect(validSearch({ term: '😄😄', category: 'people' })).toBe(true)
    expect(validSearch({ ...term, category: '__proto__' })).toBe(false)
    expect(validSearch({ term: '😄😄', category: 'wiki' })).toBe(true)
    expect(rpc).not.toHaveBeenCalled()
  })
  it('links only to portal pages and preserves pagination for enabled categories', async () => {
    const page = await searchPortal(
      asScopedRpc(async () => ({
        ...payload,
        items: [
          { ...row, kind: 'chats', url: '/chats?room=' + id },
          { ...row, kind: 'forum', url: '/forum?thread=' + id },
          { ...row, kind: 'wiki' },
        ],
        has_more: true,
        next_cursor: cursor,
      })),
      term,
    )
    expect(page.items.map((v) => v.url)).toEqual([
      '/chat?room=' + id + '&message=' + id,
      '/chats/forum?thread=' + id,
      '/wiki?page=' + id,
    ])
    expect(page.cursor).toEqual(cursor)
    for (const url of ['//example.invalid', '/\\outside', 'https://outside.invalid'])
      await expect(
        searchPortal(
          asScopedRpc(async () => ({ ...payload, items: [{ ...row, url }] })),
          term,
        ),
      ).rejects.toThrow()
    await expect(
      searchPortal(
        asScopedRpc(async () => ({ ...payload, has_more: true, next_cursor: cursor })),
        term,
        cursor,
      ),
    ).rejects.toThrow('invalid_cursor')
  })
  it('suggests a narrower query only on a server chat scan limit', async () => {
    const fail = vi.fn().mockRejectedValue({ code: '54000' })
    expect((await searchPortal(fail, term)).limited).toBe(true)
    await expect(searchPortal(fail, { ...term, category: 'jobs' })).rejects.toMatchObject({ code: '54000' })
    expect(accessDenied({ status: 403 })).toBe(true)
    expect(accessDenied({ code: '42501' })).toBe(true)
    expect(accessDenied({ status: 500 })).toBe(false)
  })
})
