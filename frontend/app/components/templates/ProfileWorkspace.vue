<script setup lang="ts">
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useToast } from '#imports'
import { z } from 'zod'
import ExportButton from '~/components/atoms/ExportButton.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import ProgressRing from '~/components/atoms/ProgressRing.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ProfileEditor from '~/components/organisms/ProfileEditor.vue'
import ProfileDetailsCard from '~/components/templates/ProfileDetailsCard.vue'
import { useInstallation } from '~/composables/useInstallation'
import { useLocale } from '~/composables/useLocale'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useProfileAvatar } from '~/composables/useProfileAvatar'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { formatDateDe, formatDateTimeDe } from '~/lib/format-cache'
import {
  hasProfileDocuments,
  readProfile,
  readProfileRoles,
  readQualificationDirectory,
  updateProfile,
  type Profile,
  type ProfileFields,
  type Qualification,
} from '~/lib/profile'
import { scopedRpc } from '~/lib/scoped-rpc'
import { fromSelectValue, selectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

const JobPreferences = defineAsyncComponent(() => import('~/components/templates/JobPreferences.vue'))
const ProfileAvatar = defineAsyncComponent(() => import('~/components/templates/ProfileAvatar.vue'))
const ProfileDocumentsSection = defineAsyncComponent(
  () => import('~/components/templates/ProfileDocumentsSection.vue'),
)
const ProfilePrivacy = defineAsyncComponent(() => import('~/components/templates/ProfilePrivacy.vue'))
const ContractsWorkspace = defineAsyncComponent(() => import('~/components/templates/ContractsWorkspace.vue'))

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
type QualificationPassport = z.infer<typeof passportSchema>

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
type HistoryItem = z.infer<typeof historyItemSchema>
type HistoryCursor = { at: string; id: string }

const historyActionLabels: Record<string, string> = {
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

const passportStatusLabels: Record<'verified' | 'expired' | 'unverified', string> = {
  verified: 'Bestätigt',
  expired: 'Abgelaufen',
  unverified: 'Nicht bestätigt',
}

const client = usePortal()
const { session, permissions } = usePortalAuth()
const { capabilities } = useInstallation()
const { locale, word } = useLocale()
const profileAvatar = useProfileAvatar()
const toast = useToast()
const avatarDialogOpen = ref(false)
const roleLabels: Record<string, string> = {
  owner: 'Inhaber',
  admin: 'Admin',
  management: 'Leitung',
  senior_lecturer: 'Senior-Dozierend',
  lecturer: 'Dozierend',
  client: 'Kunde',
  participant: 'Teilnehmend',
  guest: 'Gast',
}
const roles = shallowRef<string[]>()
const rolesFailed = ref(false)
const profile = shallowRef<Profile>()
const profileFailure = ref(false)
const saving = ref(false)
const notice = ref('')
const error = ref('')
const passportOpen = ref(false)
const passportLoading = ref(false)
const passportError = ref<'unavailable' | 'denied'>()
const passportData = shallowRef<QualificationPassport>()
const passportStatusFilter = ref<'all' | 'verified' | 'expired' | 'unverified'>('all')
const copiedHash = ref(false)
let copiedHashTimer: ReturnType<typeof setTimeout> | undefined
const historyOpen = ref(false)
const historyTopics = shallowRef<Qualification[]>([])
const historyTopicsLoading = ref(false)
const historyTopicId = ref('')
const historyItems = shallowRef<HistoryItem[]>([])
const historyCursor = shallowRef<HistoryCursor | null>(null)
const historyMore = ref(false)
const historyLoading = ref(false)
const historyError = ref<'unavailable' | 'denied'>()
let controller: AbortController | undefined
let passportController: AbortController | undefined
let historyController: AbortController | undefined

const passportFilterOptions: { value: 'all' | 'verified' | 'expired' | 'unverified'; label: string }[] = [
  { value: 'all', label: 'Alle' },
  { value: 'verified', label: 'Bestätigt' },
  { value: 'expired', label: 'Abgelaufen' },
  { value: 'unverified', label: 'Nicht bestätigt' },
]
const filteredPassportQualifications = computed(() => {
  const list = passportData.value?.data.qualifications ?? []
  if (passportStatusFilter.value === 'all') return list
  return list.filter((item) => item.status === passportStatusFilter.value)
})

function clearNotice() {
  error.value = ''
  notice.value = ''
}

function closePassport() {
  passportController?.abort()
  passportController = undefined
  passportOpen.value = false
  passportStatusFilter.value = 'all'
}

function closeHistory() {
  historyController?.abort()
  historyController = undefined
  historyOpen.value = false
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

async function load() {
  controller?.abort()
  closePassport()
  closeHistory()
  roles.value = undefined
  rolesFailed.value = false
  controller = new AbortController()
  const { signal } = controller
  profile.value = undefined
  profileFailure.value = false
  saving.value = false
  clearNotice()
  if (!client || !session.value) {
    profileFailure.value = true
    return
  }
  try {
    const row = await readProfile(client, session.value, signal)
    if (signal.aborted) return
    profile.value = row
  } catch {
    if (!signal.aborted) profileFailure.value = true
    return
  }
  try {
    const current = await readProfileRoles(client, session.value, signal)
    if (!signal.aborted) roles.value = current
  } catch {
    if (!signal.aborted) rolesFailed.value = true
  }
}

watch(
  () => session.value?.user.id,
  () => void load(),
  { immediate: true, flush: 'sync' },
)
onScopeDispose(() => {
  controller?.abort()
  passportController?.abort()
  historyController?.abort()
  clearTimeout(copiedHashTimer)
})

async function save(fields: ProfileFields) {
  const signal = controller?.signal
  if (!signal || signal.aborted || saving.value || !profile.value || !client || !session.value) return
  saving.value = true
  clearNotice()
  try {
    const saved = await updateProfile(client, session.value, profile.value, fields, signal)
    if (signal.aborted) return
    profile.value = saved
    notice.value = 'Profil gespeichert.'
    toast.add({ title: 'Profil gespeichert.', color: 'success' })
  } catch (reason) {
    if (signal.aborted) return
    const code = reason instanceof Error ? reason.message : ''
    const message =
      code === 'profile_conflict'
        ? 'Dein Profil wurde inzwischen geändert. Sichere deinen Entwurf und lade den aktuellen Stand neu.'
        : code === 'profile_invalid'
          ? 'Prüfe deine Eingaben und die Zeitzone.'
          : 'Speichern nicht bestätigt. Bitte prüfe den aktuellen Stand.'
    error.value = message
    toast.add({ description: message, color: 'error' })
  } finally {
    if (!signal.aborted) saving.value = false
  }
}

async function openPassport() {
  if (!client || !session.value || !profile.value || !controller) return
  passportController?.abort()
  const ctrl = new AbortController()
  passportController = ctrl
  const signal = AbortSignal.any([controller.signal, ctrl.signal])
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
        p_locale: locale.value,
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
  const blob = new Blob([JSON.stringify(passportData.value, null, 2)], {
    type: 'application/json;charset=utf-8',
  })
  const day = passportData.value.issued_at.slice(0, 10)
  saveBlob(blob, `qualifikationspass-${day}.json`)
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

function exportHistoryCsv() {
  if (!historyItems.value.length) return
  const topic = historyTopics.value.find((item) => item.id === historyTopicId.value)
  const slug = (topic?.title || historyTopicId.value.slice(0, 8))
    .toLowerCase()
    .replace(/[^a-z0-9äöüß-]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 40)
  downloadCsv(
    `qualifikationsverlauf-${slug || 'thema'}.csv`,
    ['Zeitpunkt', 'Aktion', 'Version', 'Bestätigt', 'Gültig bis', 'Durch', 'Begründung'],
    historyItems.value.map((entry) => [
      entry.created_at,
      historyActionLabels[entry.action] ?? entry.action,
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
  const slug = (topic?.title || historyTopicId.value.slice(0, 8))
    .toLowerCase()
    .replace(/[^a-z0-9äöüß-]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 40)
  saveBlob(
    new Blob(
      [
        JSON.stringify(
          { topic_id: historyTopicId.value, topic_title: topic?.title ?? null, items: historyItems.value },
          null,
          2,
        ),
      ],
      { type: 'application/json;charset=utf-8' },
    ),
    `qualifikationsverlauf-${slug || 'thema'}.json`,
  )
}

async function loadHistoryEntries(topicId: string, append = false) {
  if (!client || !session.value || !profile.value || !controller || !topicId) return
  historyController?.abort()
  const ctrl = new AbortController()
  historyController = ctrl
  const signal = AbortSignal.any([controller.signal, ctrl.signal])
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
        p_user_id: profile.value.id,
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
  if (!client || !session.value || !roles.value || !controller) return
  historyController?.abort()
  const ctrl = new AbortController()
  historyController = ctrl
  const signal = AbortSignal.any([controller.signal, ctrl.signal])
  historyOpen.value = true
  historyTopicsLoading.value = true
  historyError.value = undefined
  historyItems.value = []
  historyCursor.value = null
  historyMore.value = false
  historyTopicId.value = ''
  try {
    const data = await readQualificationDirectory(client, session.value, signal, roles.value)
    if (signal.aborted) return
    historyTopics.value = data.rows
    const target = (preferredTopicId && data.rows.find((row) => row.id === preferredTopicId)) || data.rows[0]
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

const hasTeachingRole = computed(() =>
  Boolean(
    roles.value?.some((role) =>
      ['lecturer', 'senior_lecturer', 'admin', 'owner', 'management'].includes(role),
    ),
  ),
)
const hasContractsTab = computed(
  () =>
    capabilities.value?.edition === 'internal' &&
    Boolean(
      roles.value?.some((role) =>
        ['lecturer', 'senior_lecturer', 'admin', 'owner', 'management', 'client'].includes(role),
      ),
    ),
)
const profileInitials = computed(() => {
  const source = (profile.value?.display_name || session.value?.user.email || '?').trim()
  const parts = source.split(/\s+/).filter(Boolean)
  if (parts.length >= 2) return `${parts[0]![0] ?? ''}${parts[1]![0] ?? ''}`.toUpperCase()
  return source.slice(0, 2).toUpperCase()
})
const showPreferences = computed(
  () =>
    capabilities.value?.edition === 'internal' &&
    Boolean(roles.value?.some((role) => role === 'lecturer' || role === 'senior_lecturer')),
)
const completeness = computed(() => {
  const current = profile.value
  if (!current) {
    return {
      percent: 0,
      checks: [] as { label: string; complete: boolean }[],
      missing: [] as string[],
    }
  }
  const checks = [
    { label: word('Anzeigename', 'Display name'), complete: Boolean(current.display_name.trim()) },
    { label: word('Zeitzone', 'Time zone'), complete: Boolean(current.time_zone?.trim()) },
    { label: word('Telefon', 'Phone'), complete: Boolean(current.phone?.trim()) },
    { label: word('E-Mail', 'Email'), complete: Boolean(session.value?.user.email?.trim()) },
  ]
  const done = checks.filter((item) => item.complete).length
  const missing = checks.filter((item) => !item.complete).map((item) => item.label)
  return {
    percent: Math.round((done / checks.length) * 100),
    checks,
    missing,
  }
})
const historyTopicItems = computed(() =>
  historyTopics.value.map((topic) =>
    selectItem(`${topic.title}${topic.archived ? ' (archiviert)' : ''}`, topic.id),
  ),
)
function onHistoryTopicChange(value: unknown) {
  const id = fromSelectValue(value)
  historyTopicId.value = id
  if (id) void loadHistoryEntries(id, false)
}
const activeTab = ref('profile')
const tabItems = computed(() => [
  { value: 'profile', slot: 'profile', label: word('Profil', 'Profile') },
  ...(hasContractsTab.value
    ? [{ value: 'contracts', slot: 'contracts', label: word('Meine Verträge', 'My contracts') }]
    : []),
])
watch(tabItems, (items) => {
  if (!items.some((item) => item.value === activeTab.value)) {
    activeTab.value = 'profile'
  }
})
</script>

<template>
  <AsyncState v-if="profileFailure" state="unavailable" @retry="load" />
  <AsyncState v-else-if="!profile" state="loading" />
  <div v-else class="grid min-w-0 gap-6">
    <PageHeader
      accent="blue"
      :level="2"
      :eyebrow="word('Mein Profil', 'My profile')"
      :title="word('Profil & Qualifikationen', 'Profile & qualifications')"
      :description="
        word(
          'Pflege deine persönlichen Angaben, Qualifikationen und Nachweise.',
          'Manage your personal details, qualifications and evidence.',
        )
      "
    >
      <template #actions>
        <UButton
          v-if="hasTeachingRole"
          color="neutral"
          variant="outline"
          icon="i-lucide-file-json"
          class="rounded-full"
          @click="openPassport"
        >
          {{ word('Qualifikationspass', 'Qualification passport') }}
        </UButton>
        <UButton
          v-if="hasTeachingRole"
          color="neutral"
          variant="outline"
          icon="i-lucide-history"
          class="rounded-full"
          @click="openHistory()"
        >
          {{ word('Verlauf', 'History') }}
        </UButton>
        <UButton
          v-if="showPreferences"
          to="/calendar"
          color="neutral"
          variant="outline"
          icon="i-lucide-calendar-days"
          class="rounded-full"
        >
          {{ word('Verfügbarkeiten', 'Availability') }}
        </UButton>
        <UButton
          to="/settings"
          color="primary"
          variant="soft"
          icon="i-lucide-sliders-horizontal"
          class="rounded-full"
        >
          {{ word('Einstellungen', 'Settings') }}
        </UButton>
        <UButton
          to="/files"
          color="neutral"
          variant="outline"
          icon="i-lucide-folder-open"
          class="rounded-full"
        >
          {{ word('Meine Dateien', 'My files') }}
        </UButton>
      </template>
    </PageHeader>
    <UTabs
      :model-value="activeTab"
      :items="tabItems"
      :aria-label="word('Profilbereiche', 'Profile sections')"
      class="w-full min-w-0"
      :ui="{ content: 'min-w-0 pt-2' }"
      @update:model-value="activeTab = String($event)"
    >
      <template #profile>
        <div class="grid min-w-0 gap-5">
          <UCard
            :class="
              portalCardClass({
                accent: completeness.percent === 100 ? 'mint' : 'blue',
                surface: 'tinted',
              })
            "
            :ui="{ body: 'grid gap-4 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-center' }"
            :aria-label="word('Profilübersicht', 'Profile overview')"
          >
            <div class="flex min-w-0 items-center gap-4">
              <UButton
                type="button"
                color="neutral"
                variant="ghost"
                class="group relative size-20 shrink-0 overflow-hidden rounded-full border-2 border-hairline bg-surface-muted p-0 shadow-sm hover:border-primary"
                :aria-label="word('Profilbild bearbeiten', 'Edit profile picture')"
                @click="avatarDialogOpen = true"
              >
                <img
                  v-if="profileAvatar.url.value"
                  :src="profileAvatar.url.value"
                  :alt="profile.display_name || word('Profilbild', 'Profile picture')"
                  class="size-full object-cover"
                />
                <span
                  v-else
                  class="grid size-full place-items-center bg-tone/15 font-display text-xl font-semibold text-tone"
                >
                  {{ profileInitials }}
                </span>
                <span
                  class="absolute inset-x-0 bottom-0 grid place-items-center bg-background/80 py-1 text-foreground transition-opacity sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-visible:opacity-100"
                >
                  <UIcon name="i-lucide-camera" class="size-3.5" aria-hidden="true" />
                </span>
              </UButton>
              <div class="grid min-w-0 gap-1.5">
                <h3 class="truncate font-display text-xl font-semibold tracking-tight">
                  {{ profile.display_name || session?.user.email || word('Mein Profil', 'My profile') }}
                </h3>
                <p v-if="session?.user.email" class="truncate text-sm text-muted-foreground">
                  {{ session.user.email }}
                </p>
                <div v-if="roles?.length" class="flex flex-wrap gap-1.5">
                  <UBadge
                    v-for="role in roles"
                    :key="role"
                    :color="completeness.percent === 100 ? 'success' : 'primary'"
                    variant="soft"
                  >
                    {{ roleLabels[role] ?? role }}
                  </UBadge>
                </div>
                <div class="flex flex-wrap items-center gap-1.5 pt-1">
                  <UBadge
                    v-for="item in completeness.checks"
                    :key="item.label"
                    :color="item.complete ? 'success' : 'warning'"
                    variant="soft"
                    :icon="item.complete ? 'i-lucide-circle-check' : 'i-lucide-circle-dashed'"
                    class="tabular-nums"
                  >
                    {{ item.label }}
                  </UBadge>
                </div>
              </div>
            </div>
            <div class="flex items-center gap-3 sm:flex-col sm:items-end sm:gap-1.5">
              <ProgressRing
                :value="completeness.percent"
                :label="word('Profil-Vollständigkeit', 'Profile completeness')"
                :stroke-class="completeness.percent === 100 ? 'stroke-success' : 'stroke-primary'"
                size="md"
              />
              <span class="max-w-44 text-xs text-muted-foreground sm:text-right">
                {{
                  completeness.missing.length
                    ? `${word('Noch offen:', 'Still open:')} ${completeness.missing.join(', ')}`
                    : word('Alle Basisangaben hinterlegt.', 'All basic details completed.')
                }}
              </span>
            </div>
          </UCard>
          <div class="grid min-w-0 items-start gap-6 xl:grid-cols-[minmax(0,1fr)_minmax(0,1fr)]">
            <div class="grid min-w-0 gap-5">
              <UCard :class="portalCardClass({ accent: 'blue' })">
                <ProfileEditor
                  :profile="profile"
                  :busy="saving"
                  :notice="notice"
                  :error="error"
                  @edit="clearNotice"
                  @save="save"
                  @reload="load"
                />
              </UCard>
              <ProfileDetailsCard
                v-if="client && session && controller"
                :key="'details-' + profile.id"
                :ctx="{ client, session, permissions, signal: controller.signal }"
                :show-teaching-experience="hasTeachingRole"
              />
              <ProfilePrivacy
                v-if="client && session && controller"
                :key="profile.id + '-' + profile.phone"
                :ctx="{ client, session, permissions, signal: controller.signal }"
              />
            </div>
            <div class="grid min-w-0 content-start gap-5">
              <JobPreferences v-if="showPreferences" />
              <AsyncState v-if="rolesFailed" state="unavailable" @retry="load" />
              <AsyncState v-else-if="!roles" state="loading" />
              <ProfileDocumentsSection
                v-else-if="hasProfileDocuments(roles)"
                :roles="roles"
                @open-history="openHistory($event)"
              />
            </div>
          </div>
        </div>
      </template>
      <template #contracts><ContractsWorkspace embedded /></template>
    </UTabs>
    <UModal
      v-if="avatarDialogOpen && client && session && controller"
      :open="avatarDialogOpen"
      :title="word('Profilbild bearbeiten', 'Edit profile picture')"
      :description="
        word(
          'Lade ein neues Profilbild hoch oder blende dein aktuelles Bild aus.',
          'Upload a new profile picture or hide your current image.',
        )
      "
      :ui="{ content: 'w-[min(32rem,calc(100%-2rem))] max-w-none' }"
      @update:open="avatarDialogOpen = $event"
    >
      <template #body>
        <ProfileAvatar :key="profile.id" :ctx="{ client, session, permissions, signal: controller.signal }" />
      </template>
    </UModal>
    <UModal
      v-if="passportOpen"
      :open="passportOpen"
      title="Qualifikationspass"
      description="Signierter Stand deiner hinterlegten und bestätigten Qualifikationen."
      :ui="{ content: 'w-[min(46rem,calc(100%-2rem))] max-w-none' }"
      @update:open="!$event && closePassport()"
    >
      <template #body>
        <div class="grid gap-4 text-sm">
          <AsyncState v-if="passportLoading" state="loading" />
          <AsyncState v-else-if="passportError" :state="passportError" @retry="openPassport" />
          <template v-else-if="passportData">
            <div class="grid gap-1.5 rounded-xl border border-hairline bg-surface-muted/35 p-3">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <strong class="font-semibold wrap-anywhere">
                  {{ passportData.data.display_name || profile.display_name }}
                </strong>
                <time class="text-xs text-muted-foreground tabular-nums" :datetime="passportData.issued_at">
                  Stand: {{ formatDateTimeDe(passportData.issued_at) }}
                </time>
              </div>
              <p class="flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground break-all">
                <span>SHA-256: <code>{{ passportData.hash }}</code></span>
                <UButton
                  type="button"
                  color="neutral"
                  variant="ghost"
                  size="xs"
                  square
                  :icon="copiedHash ? 'i-lucide-check' : 'i-lucide-copy'"
                  class="size-6 min-h-6 shrink-0 rounded-full p-0"
                  aria-label="SHA-256-Prüfsumme kopieren"
                  @click="copyPassportHash"
                />
              </p>
              <p
                v-if="passportData.data.self_declared.languages.length"
                class="text-xs text-muted-foreground"
              >
                Sprachen: {{ passportData.data.self_declared.languages.join(', ') }}
              </p>
            </div>
            <div
              v-if="passportData.data.qualifications.length"
              class="flex flex-wrap gap-1.5"
              role="group"
              aria-label="Qualifikationsstatus filtern"
            >
              <UButton
                v-for="opt in passportFilterOptions"
                :key="opt.value"
                type="button"
                size="sm"
                class="rounded-full"
                :color="passportStatusFilter === opt.value ? 'primary' : 'neutral'"
                :variant="passportStatusFilter === opt.value ? 'solid' : 'outline'"
                :aria-pressed="passportStatusFilter === opt.value"
                @click="passportStatusFilter = opt.value"
              >
                {{ opt.label }}
              </UButton>
            </div>
            <AsyncState
              v-if="!passportData.data.qualifications.length"
              state="empty"
              message="Keine Qualifikationen im Pass enthalten."
            />
            <AsyncState
              v-else-if="!filteredPassportQualifications.length"
              state="empty"
              message="Keine Qualifikationen entsprechen dem gewählten Status."
            />
            <ul v-else class="divide-y divide-hairline/80 rounded-xl border border-hairline">
              <li
                v-for="item in filteredPassportQualifications"
                :key="item.topic_id"
                class="flex flex-wrap items-center justify-between gap-2 p-3"
              >
                <div class="min-w-0">
                  <p class="font-medium wrap-anywhere">
                    {{ item.label_de || item.label_en || item.topic_id }}
                    {{ item.archived ? '(archiviert)' : '' }}
                  </p>
                  <p v-if="item.valid_until" class="text-xs text-muted-foreground tabular-nums">
                    Gültig bis {{ formatDateDe(item.valid_until) }}
                  </p>
                </div>
                <UBadge
                  :color="
                    item.status === 'verified' ? 'success' : item.status === 'expired' ? 'error' : 'warning'
                  "
                  variant="soft"
                >
                  {{ passportStatusLabels[item.status] }}
                </UBadge>
              </li>
            </ul>
          </template>
        </div>
      </template>
      <template #footer>
        <div class="flex w-full flex-wrap justify-end gap-2">
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            class="rounded-full"
            @click="closePassport"
          >
            Schließen
          </UButton>
          <ExportButton
            v-if="passportData"
            format="csv"
            :disabled="!filteredPassportQualifications.length"
            @click="exportPassportCsv"
          >
            CSV exportieren
          </ExportButton>
          <UButton
            v-if="passportData"
            type="button"
            color="primary"
            variant="solid"
            icon="i-lucide-download"
            class="rounded-full bg-linear-110 from-brand to-brand-deep text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
            @click="exportPassportJson"
          >
            JSON exportieren
          </UButton>
        </div>
      </template>
    </UModal>
    <UModal
      v-if="historyOpen"
      :open="historyOpen"
      title="Qualifikationsverlauf"
      description="Prüf- und Änderungsprotokoll je Thema."
      :ui="{ content: 'w-[min(42rem,calc(100%-2rem))] max-w-none' }"
      @update:open="!$event && closeHistory()"
    >
      <template #body>
        <div class="grid gap-3 text-sm">
          <AsyncState v-if="historyTopicsLoading" state="loading" />
          <AsyncState
            v-else-if="historyError && !historyTopics.length"
            :state="historyError"
            @retry="openHistory(historyTopicId || undefined)"
          />
          <AsyncState
            v-else-if="!historyTopics.length"
            state="empty"
            message="Noch keine Qualifikationen hinterlegt."
          />
          <template v-else>
            <USelect
              :model-value="historyTopicId || undefined"
              :items="historyTopicItems"
              value-key="value"
              label-key="label"
              aria-label="Qualifikation auswählen"
              :disabled="historyLoading"
              class="w-full"
              @update:model-value="onHistoryTopicChange"
            />
            <AsyncState v-if="historyLoading && !historyItems.length" state="loading" />
            <AsyncState
              v-else-if="historyError && !historyItems.length"
              :state="historyError"
              @retry="loadHistoryEntries(historyTopicId, false)"
            />
            <AsyncState
              v-else-if="!historyItems.length"
              state="empty"
              message="Noch keine Verlaufseinträge für dieses Thema."
            />
            <ul
              v-else
              class="divide-y divide-hairline/80 rounded-xl border border-hairline bg-surface-muted/30"
            >
              <li v-for="entry in historyItems" :key="entry.id" class="grid gap-1.5 p-3">
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <div class="flex flex-wrap items-center gap-2">
                    <UBadge
                      :color="entry.verified ? 'success' : entry.verified === false ? 'warning' : 'neutral'"
                      :variant="entry.verified === null ? 'outline' : 'soft'"
                    >
                      {{ historyActionLabels[entry.action] ?? entry.action }}
                    </UBadge>
                    <span class="text-xs text-muted-foreground tabular-nums">v{{ entry.version }}</span>
                  </div>
                  <time class="text-xs text-muted-foreground tabular-nums" :datetime="entry.created_at">
                    {{ formatDateTimeDe(entry.created_at) }}
                  </time>
                </div>
                <p v-if="entry.actor_name" class="text-xs text-muted-foreground wrap-anywhere">
                  Durch: {{ entry.actor_name }}
                </p>
                <p v-if="entry.valid_until" class="text-xs text-muted-foreground tabular-nums">
                  Gültig bis: {{ formatDateTimeDe(entry.valid_until) }}
                </p>
                <p v-if="entry.basis" class="text-xs wrap-anywhere">{{ entry.basis }}</p>
              </li>
            </ul>
            <UAlert
              v-if="historyError && historyItems.length"
              role="alert"
              color="error"
              variant="subtle"
              title="Weitere Einträge konnten nicht geladen werden."
            />
            <UButton
              v-if="historyMore"
              type="button"
              color="neutral"
              variant="outline"
              size="sm"
              class="justify-self-start rounded-full"
              :disabled="historyLoading"
              @click="loadHistoryEntries(historyTopicId, true)"
            >
              {{ historyLoading ? 'Wird geladen …' : 'Ältere Einträge laden' }}
            </UButton>
          </template>
        </div>
      </template>
      <template #footer>
        <div class="flex w-full flex-wrap justify-end gap-2">
          <UButton type="button" color="neutral" variant="outline" class="rounded-full" @click="closeHistory">
            Schließen
          </UButton>
          <ExportButton v-if="historyItems.length" format="csv" @click="exportHistoryCsv">
            CSV exportieren
          </ExportButton>
          <ExportButton v-if="historyItems.length" format="json" @click="exportHistoryJson">
            JSON exportieren
          </ExportButton>
        </div>
      </template>
    </UModal>
  </div>
</template>
