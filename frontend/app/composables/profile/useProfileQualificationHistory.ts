import { computed, onScopeDispose, ref, shallowRef, type Ref } from 'vue'
import { z } from 'zod'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { downloadCsv, downloadJson } from '~/lib/csv-export'
import { readQualificationDirectory, type Profile, type Qualification } from '~/lib/profile'
import { scopedRpc } from '~/lib/scoped-rpc'
import { fromSelectValue, selectItem } from '~/lib/select-items'
import { abortSignalAny } from '~/lib/abort-signal'

const historyItemSchema = z.object({
  id: z.uuid(),
  action: z.string(),
  version: z.number().int(),
  evidence_id: z.uuid().nullable(),
  verified: z.boolean().nullable(),
  valid_until: z.iso.datetime({ offset: true }).nullable(),
  basis: z.string().nullable(),
  actor_name: z.string().nullable(),
  created_at: z.iso.datetime({ offset: true }),
})
const historyPageSchema = z.object({
  items: z.array(historyItemSchema),
  next_cursor: z.object({ at: z.iso.datetime({ offset: true }), id: z.uuid() }).nullable(),
  has_more: z.boolean(),
})
export type QualificationHistoryItem = z.infer<typeof historyItemSchema>
type HistoryCursor = { at: string; id: string }

export const qualificationHistoryActionLabels: Record<string, string> = {
  attest: 'Bestätigt',
  verified: 'Bestätigt',
  revoke: 'Widerrufen',
  revoked: 'Widerrufen',
  evidence: 'Nachweis aktualisiert',
  evidence_bound: 'Nachweis verknüpft',
  evidence_removed: 'Nachweis entfernt',
  selected: 'Ausgewählt',
  removed: 'Entfernt',
}

export function useProfileQualificationHistory(opts: {
  profile: Ref<Profile | undefined>
  roles: Ref<string[] | undefined>
  getSignal: () => AbortSignal | undefined
}) {
  const client = usePortal()
  const { session, permissions } = usePortalAuth()

  const historyOpen = ref(false)
  const historyTopics = shallowRef<Qualification[]>([])
  const historyTopicsLoading = ref(false)
  const historyTopicId = ref('')
  const historyItems = shallowRef<QualificationHistoryItem[]>([])
  const historyCursor = shallowRef<HistoryCursor | null>(null)
  const historyMore = ref(false)
  const historyLoading = ref(false)
  const historyError = ref<'unavailable' | 'denied'>()
  let historyController: AbortController | undefined

  const historyTopicItems = computed(() =>
    historyTopics.value.map((topic) =>
      selectItem(`${topic.title}${topic.archived ? ' (archiviert)' : ''}`, topic.id),
    ),
  )

  function closeHistory() {
    historyController?.abort()
    historyController = undefined
    historyOpen.value = false
  }

  function topicSlug(): string {
    const topic = historyTopics.value.find((item) => item.id === historyTopicId.value)
    return (
      (topic?.title || historyTopicId.value.slice(0, 8))
        .toLowerCase()
        .replace(/[^a-z0-9äöüß-]+/g, '-')
        .replace(/^-+|-+$/g, '')
        .slice(0, 40) || 'thema'
    )
  }

  function exportHistoryCsv() {
    if (!historyItems.value.length) return
    downloadCsv(
      `qualifikationsverlauf-${topicSlug()}.csv`,
      ['Zeitpunkt', 'Aktion', 'Version', 'Bestätigt', 'Gültig bis', 'Durch', 'Begründung'],
      historyItems.value.map((entry) => [
        entry.created_at,
        qualificationHistoryActionLabels[entry.action] ?? entry.action,
        entry.version,
        entry.verified === null ? '' : entry.verified ? 'Ja' : 'Nein',
        entry.valid_until ?? '',
        entry.actor_name ?? '',
        entry.basis ?? '',
      ]),
    )
  }

  function exportHistoryJson() {
    if (!historyItems.value.length) return
    const topic = historyTopics.value.find((item) => item.id === historyTopicId.value)
    downloadJson(
      { topic_id: historyTopicId.value, topic_title: topic?.title ?? null, items: historyItems.value },
      `qualifikationsverlauf-${topicSlug()}.json`,
    )
  }

  async function loadHistoryEntries(topicId: string, append = false) {
    const baseSignal = opts.getSignal()
    if (!client || !session.value || !opts.profile.value || !baseSignal || !topicId) return
    historyController?.abort()
    const ctrl = new AbortController()
    historyController = ctrl
    const signal = abortSignalAny([baseSignal, ctrl.signal])
    historyLoading.value = true
    historyError.value = undefined
    if (!append) {
      historyItems.value = []
      historyCursor.value = null
      historyMore.value = false
    }
    try {
      const cursor = append ? historyCursor.value : null
      const raw = await scopedRpc(
        { client, session: session.value, permissions: permissions.value, signal },
        'qualification_history',
        {
          p_user_id: opts.profile.value.id,
          p_topic_id: topicId,
          p_before_at: cursor?.at ?? null,
          p_before_id: cursor?.id ?? null,
          p_limit: 20,
        },
      )
      if (signal.aborted) return
      const parsed = historyPageSchema.parse(raw)
      historyItems.value = append ? [...historyItems.value, ...parsed.items] : parsed.items
      historyCursor.value = parsed.next_cursor
      historyMore.value = parsed.has_more
    } catch (cause) {
      if (!signal.aborted) {
        const code = cause && typeof cause === 'object' && 'code' in cause ? String(cause.code) : ''
        historyError.value = code === '42501' ? 'denied' : 'unavailable'
      }
    } finally {
      if (historyController === ctrl) historyController = undefined
      if (!signal.aborted) historyLoading.value = false
    }
  }

  async function openHistory(preferredTopicId?: string) {
    const baseSignal = opts.getSignal()
    if (!client || !session.value || !opts.roles.value || !baseSignal) return
    historyController?.abort()
    const ctrl = new AbortController()
    historyController = ctrl
    const signal = abortSignalAny([baseSignal, ctrl.signal])
    historyOpen.value = true
    historyTopicsLoading.value = true
    historyError.value = undefined
    historyItems.value = []
    historyCursor.value = null
    historyMore.value = false
    historyTopicId.value = ''
    try {
      const data = await readQualificationDirectory(client, session.value, signal, opts.roles.value)
      if (signal.aborted) return
      historyTopics.value = data.rows
      const target =
        (preferredTopicId && data.rows.find((row) => row.id === preferredTopicId)) || data.rows[0]
      if (target) {
        historyTopicId.value = target.id
        historyTopicsLoading.value = false
        await loadHistoryEntries(target.id, false)
      }
    } catch (cause) {
      if (!signal.aborted) {
        const code = cause && typeof cause === 'object' && 'code' in cause ? String(cause.code) : ''
        historyError.value = code === '42501' ? 'denied' : 'unavailable'
      }
    } finally {
      if (historyController === ctrl) historyController = undefined
      if (!signal.aborted) historyTopicsLoading.value = false
    }
  }

  function onHistoryTopicChange(value: unknown) {
    const id = fromSelectValue(value)
    historyTopicId.value = id
    if (id) void loadHistoryEntries(id, false)
  }

  onScopeDispose(() => {
    historyController?.abort()
  })

  return {
    historyOpen,
    historyTopics,
    historyTopicsLoading,
    historyTopicId,
    historyItems,
    historyMore,
    historyLoading,
    historyError,
    historyTopicItems,
    openHistory,
    closeHistory,
    loadHistoryEntries,
    onHistoryTopicChange,
    exportHistoryCsv,
    exportHistoryJson,
  }
}
