import { computed, onScopeDispose, ref, shallowRef, type ComputedRef, type Ref } from 'vue'
import { z } from 'zod'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { downloadCsv, downloadJson } from '~/lib/csv-export'
import type { Profile } from '~/lib/profile'
import { scopedRpc } from '~/lib/scoped-rpc'
import { abortSignalAny } from '~/lib/abort-signal'

const passportQualificationSchema = z.object({
  topic_id: z.uuid(),
  label_de: z.string().nullable(),
  label_en: z.string().nullable(),
  archived: z.boolean(),
  status: z.enum(['verified', 'expired', 'unverified']),
  verified: z.boolean(),
  valid_until: z.string().nullable(),
  record_version: z.number().int(),
  current_evidence_status: z.string(),
})
const passportSchema = z.object({
  issued_at: z.string(),
  hash: z.string(),
  data: z.object({
    type: z.literal('qualification_passport'),
    schema_version: z.number().int(),
    locale: z.string(),
    issued_at: z.string(),
    display_name: z.string().nullable(),
    time_zone: z.string().nullable(),
    self_declared: z.object({
      country: z.string(),
      languages: z.array(z.string()),
      teaching_experience: z.string(),
    }),
    qualifications: z.array(passportQualificationSchema),
  }),
})
export type QualificationPassport = z.infer<typeof passportSchema>
export type PassportStatusFilter = 'all' | 'verified' | 'expired' | 'unverified'

export const passportStatusLabels: Record<'verified' | 'expired' | 'unverified', string> = {
  verified: 'Bestätigt',
  expired: 'Abgelaufen',
  unverified: 'Nicht bestätigt',
}

export function useProfilePassport(opts: {
  profile: Ref<Profile | undefined>
  isRealLecturer: ComputedRef<boolean>
  locale: Ref<string>
  getSignal: () => AbortSignal | undefined
}) {
  const client = usePortal()
  const { session, permissions } = usePortalAuth()

  const passportOpen = ref(false)
  const passportLoading = ref(false)
  const passportError = ref<'unavailable' | 'denied'>()
  const passportData = shallowRef<QualificationPassport>()
  const passportStatusFilter = ref<PassportStatusFilter>('all')
  const copiedHash = ref(false)
  let copiedHashTimer: ReturnType<typeof setTimeout> | undefined
  let passportController: AbortController | undefined

  const filteredPassportQualifications = computed(() => {
    const list = passportData.value?.data.qualifications ?? []
    if (passportStatusFilter.value === 'all') return list
    return list.filter((item) => item.status === passportStatusFilter.value)
  })

  function closePassport() {
    passportController?.abort()
    passportController = undefined
    passportOpen.value = false
    passportStatusFilter.value = 'all'
  }

  async function copyPassportHash() {
    const hash = passportData.value?.hash
    if (!hash) return
    try {
      await navigator.clipboard.writeText(hash)
      copiedHash.value = true
      clearTimeout(copiedHashTimer)
      copiedHashTimer = setTimeout(() => {
        copiedHash.value = false
      }, 1800)
    } catch {
      copiedHash.value = false
    }
  }

  async function openPassport() {
    const baseSignal = opts.getSignal()
    if (!client || !session.value || !opts.profile.value || !baseSignal || !opts.isRealLecturer.value) return
    passportController?.abort()
    const ctrl = new AbortController()
    passportController = ctrl
    const signal = abortSignalAny([baseSignal, ctrl.signal])
    passportOpen.value = true
    passportLoading.value = true
    passportError.value = undefined
    passportData.value = undefined
    passportStatusFilter.value = 'all'
    try {
      const raw = await scopedRpc(
        { client, session: session.value, permissions: permissions.value, signal },
        'own_qualification_passport',
        {
          p_locale: opts.locale.value,
          p_as_of: new Date().toISOString(),
        },
      )
      if (signal.aborted) return
      passportData.value = passportSchema.parse(raw)
    } catch (cause) {
      if (!signal.aborted) {
        const code = cause && typeof cause === 'object' && 'code' in cause ? String(cause.code) : ''
        passportError.value = code === '42501' ? 'denied' : 'unavailable'
      }
    } finally {
      if (passportController === ctrl) passportController = undefined
      if (!signal.aborted) passportLoading.value = false
    }
  }

  function exportPassportJson() {
    if (!passportData.value) return
    const day = passportData.value.issued_at.slice(0, 10)
    downloadJson(passportData.value, `qualifikationspass-${day}.json`)
  }

  function exportPassportCsv() {
    if (!passportData.value || !filteredPassportQualifications.value.length) return
    const day = passportData.value.issued_at.slice(0, 10)
    downloadCsv(
      `qualifikationspass-${day}.csv`,
      ['Thema', 'Status', 'Gültig bis', 'Archiviert', 'Version', 'Nachweisstatus'],
      filteredPassportQualifications.value.map((item) => [
        item.label_de || item.label_en || item.topic_id,
        passportStatusLabels[item.status],
        item.valid_until ?? '',
        item.archived ? 'Ja' : 'Nein',
        item.record_version,
        item.current_evidence_status,
      ]),
    )
  }

  onScopeDispose(() => {
    passportController?.abort()
    clearTimeout(copiedHashTimer)
  })

  return {
    passportOpen,
    passportLoading,
    passportError,
    passportData,
    passportStatusFilter,
    copiedHash,
    filteredPassportQualifications,
    openPassport,
    closePassport,
    copyPassportHash,
    exportPassportJson,
    exportPassportCsv,
  }
}
