import { onScopeDispose, reactive } from 'vue'
import { usePortal } from './usePortal'
import { usePortalAuth } from './usePortalAuth'
import { evidenceApi, type Review, type Certificate } from '~/lib/profile-evidence'
import type { DocumentCursor } from '~/lib/profile'
import { safeRandomUuid } from '~/lib/random-uuid'

export function useProfileEvidence() {
  const client = usePortal()
  const { session } = usePortalAuth()
  const state = reactive({
    topic: '',
    busy: false,
    error: '',
    notice: '',
    review: undefined as Review | undefined,
    options: [] as Certificate[],
    cursor: undefined as DocumentCursor | undefined,
  })
  let controller: AbortController | undefined
  function reset() {
    controller?.abort()
    controller = undefined
    Object.assign(state, {
      topic: '',
      busy: false,
      error: '',
      notice: '',
      review: undefined,
      options: [],
      cursor: undefined,
    })
  }
  onScopeDispose(reset)
  async function open(topic: string) {
    if (state.busy || !client || !session.value) return
    reset()
    if (!topic) return
    state.topic = topic
    controller = new AbortController()
    const signal = controller.signal
    const api = evidenceApi(client, session.value, signal)
    state.busy = true
    try {
      const review = await api.read(topic)
      if (!signal.aborted) state.review = review
    } catch {
      if (!signal.aborted) state.error = 'Die Freigabe konnte nicht geladen werden.'
    } finally {
      if (!signal.aborted) state.busy = false
    }
    if (!signal.aborted && state.review) await more()
  }
  async function more() {
    const signal = controller?.signal
    if (state.busy || !client || !session.value || !signal || signal.aborted || !state.review) return
    state.busy = true
    state.error = ''
    try {
      const page = await evidenceApi(client, session.value, signal).list(state.cursor)
      if (signal.aborted) return
      const seen = new Set(state.options.map((option) => option.version_id))
      for (const option of page.items) {
        if (seen.has(option.version_id)) throw new Error('profile_cursor')
        seen.add(option.version_id)
      }
      state.options.push(...page.items)
      state.cursor = page.next_cursor ?? undefined
    } catch {
      if (!signal.aborted) state.error = 'Die Zertifikate konnten nicht geladen werden.'
    } finally {
      if (!signal.aborted) state.busy = false
    }
  }
  async function save(version: string | null) {
    const signal = controller?.signal
    const file = state.options.find((option) => option.version_id === version)
    if (
      state.busy ||
      !client ||
      !session.value ||
      !signal ||
      signal.aborted ||
      !state.review ||
      (version !== null && !file)
    )
      return
    state.busy = true
    state.error = ''
    state.notice = ''
    try {
      const result = await evidenceApi(client, session.value, signal).save(
        state.review,
        file ?? null,
        safeRandomUuid(),
      )
      if (signal.aborted) return
      state.review = result
      state.notice = file ? 'Zertifikat freigegeben.' : 'Freigabe zurückgezogen.'
    } catch {
      if (!signal.aborted) {
        state.error = 'Änderung nicht bestätigt. Bitte lade den aktuellen Stand neu.'
        state.review = undefined
      }
    } finally {
      if (!signal.aborted) state.busy = false
    }
  }
  return { state, open, more, save, reset }
}
