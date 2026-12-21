import { expect, describe, it, vi } from 'vitest'
import {
  acknowledge,
  adminNotices,
  formDefaults,
  noticeCommand,
  noticeDetail,
  noticeRevision,
  notices,
  sendNotice,
  visible,
  type AdminAnnouncement,
  type AnnouncementSummary,
} from '../app/lib/announcements'
import { requestKey } from '../app/lib/request-key'
const id = crypto.randomUUID(),
  revision = crypto.randomUUID(),
  now = new Date().toISOString()
const before = new Date(Date.now() - 86400000).toISOString(),
  after = new Date(Date.now() + 86400000).toISOString()
const record: AdminAnnouncement = {
  id,
  version: 3,
  archived_at: null,
  updated_at: now,
  published: null,
  draft: {
    announcement_id: id,
    id: revision,
    revision: 1,
    title_de: 'Ferienplan',
    body_de: 'Im Juli',
    title_en: 'Holidays',
    body_en: 'In July',
    important: true,
    starts_at: before,
    ends_at: after,
    time_zone: 'Europe/Berlin',
    audience_roles: ['client'],
    created_at: now,
    created_by: crypto.randomUUID(),
  },
}
const row: AnnouncementSummary = {
  id,
  version: 3,
  archived_at: null,
  updated_at: now,
  draft_revision_id: revision,
  published_revision_id: null,
  title_de: 'Ferienplan',
  title_en: 'Holidays',
  state: 'draft',
  has_draft: true,
}
const item = { ...record.draft, published_at: now, acknowledged_at: null }
describe('Announcement contracts', () => {
  it('requests only three unacknowledged items, rejects unrelated revisions and previously acknowledged banners', async () => {
    const request = vi
      .fn()
      .mockResolvedValueOnce({ items: [item], has_more: false, as_of: now, next_cursor: null })
    expect((await notices(request, '', undefined, true)).items).toHaveLength(1)
    expect(request).toHaveBeenLastCalledWith('announcements', {
      p_limit: 3,
      p_unacknowledged: true,
      p_before_at: null,
      p_before_id: null,
      p_search: '',
    })
    request.mockResolvedValueOnce(item)
    await expect(noticeRevision(request, id)).rejects.toMatchObject({ status: 403 })
    request.mockResolvedValueOnce({
      items: [{ ...item, acknowledged_at: now }],
      has_more: false,
      as_of: now,
      next_cursor: null,
    })
    await expect(notices(request, '', undefined, true)).rejects.toMatchObject({ status: 403 })
  })
  it('enforces end-exclusive windows and exact revision acknowledgements', async () => {
    const request = vi.fn().mockResolvedValue(now)
    expect(visible(item, Date.parse(after))).toBe(false)
    await expect(acknowledge(request, { ...item, ends_at: before })).rejects.toMatchObject({ status: 403 })
    await expect(acknowledge(request, { ...item, acknowledged_at: now })).rejects.toMatchObject({
      status: 403,
    })
    await acknowledge(request, item)
    expect(request).toHaveBeenCalledTimes(1)
    expect(request).toHaveBeenCalledWith('acknowledge_announcement', { p_revision_id: revision })
  })
  it('guards admin permissions and requires matching draft, published and record versions', async () => {
    const request = vi.fn().mockResolvedValue(record)
    await expect(adminNotices(request, false, '', '')).rejects.toMatchObject({ status: 403 })
    expect(request).not.toHaveBeenCalled()
    await expect(noticeDetail(request, true, { ...row, version: 1 })).rejects.toThrow('conflict')
    await expect(noticeDetail(request, true, { ...row, draft_revision_id: id })).rejects.toThrow('conflict')
    expect(() => noticeCommand(false, { action: 'archive' }, record)).toThrow()
  })
  it('keeps schedule precision for existing drafts and requires legacy audience confirmation', () => {
    const source = {
      ...record,
      draft: {
        ...record.draft,
        audience_roles: ['owner'] as ['owner'],
        starts_at: '2026-10-25T01:30:18.123456Z',
        ends_at: '2026-10-25T01:31:45.123456Z',
      },
    }
    const values = formDefaults(source.draft)
    expect(values.audience_roles).toEqual([])
    expect(() => noticeCommand(true, { action: 'save', values, confirmed: false }, source)).toThrow()
    expect(noticeCommand(true, { action: 'save', values, confirmed: true }, source).p_payload).toMatchObject({
      starts_at: source.draft.starts_at,
      ends_at: source.draft.ends_at,
    })
    expect(() => noticeCommand(true, { action: 'publish' }, source)).toThrow()
  })
  it('pins publish and replay keys, rejects unconfirmed receipts, future or already published drafts', async () => {
    const cmd = noticeCommand(true, { action: 'publish' }, record)
    const key = requestKey(cmd)
    expect(requestKey(cmd, key).key).toBe(key.key)
    expect(requestKey({ ...cmd, p_expected_version: 4 }, key).key).not.toBe(key.key)
    const request = vi.fn().mockResolvedValue(record)
    await expect(sendNotice(request, cmd, key.key)).rejects.toMatchObject({ status: 403 })
    expect(request).toHaveBeenCalledWith('manage_announcement', {
      p_action: 'publish',
      p_request_id: key.key,
      p_expected_version: 3,
      p_payload: {},
      p_id: id,
    })
    expect(() =>
      noticeCommand(true, { action: 'publish' }, { ...record, draft: { ...record.draft, starts_at: after } }),
    ).toThrow()
    expect(() => noticeCommand(true, { action: 'publish' }, { ...record, published: item })).toThrow()
  })
})
