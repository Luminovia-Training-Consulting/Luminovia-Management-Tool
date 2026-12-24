<script setup lang="ts">
import {
  CalendarDays,
  Check,
  CheckCircle2,
  CircleDashed,
  Copy,
  Download,
  FileJson,
  FolderOpen,
  History,
  Palette,
  SlidersHorizontal,
} from 'lucide-vue-next'
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import ExportButton from '~/components/atoms/ExportButton.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import ThemePicker from '~/components/atoms/ThemePicker.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ProfileEditor from '~/components/organisms/ProfileEditor.vue'
import ProfileDetailsCard from '~/components/templates/ProfileDetailsCard.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Select from '~/components/ui/Select.vue'
import Tabs from '~/components/ui/Tabs.vue'
import { useInstallation } from '~/composables/useInstallation'
import { useLocale } from '~/composables/useLocale'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { hydrateTheme, useThemePreference, type ThemeChoice } from '~/composables/useTheme'
import { persistUiPreferencePatch } from '~/lib/account-settings'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { formatDateDe, formatDateTimeDe } from '~/lib/format-cache'
import type { AppLocale } from '~/lib/i18n'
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
const { locale, setLocale, word } = useLocale()
const theme = useThemePreference()
const appearanceNotice = ref('')
const appearanceSaving = ref(false)
async function chooseProfileTheme(value: ThemeChoice) {
  hydrateTheme(value, { force: true })
  if (!client || !session.value || !capabilities.value?.writable || !controller) {
    appearanceNotice.value = word('Farbschema aktualisiert.', 'Colour scheme updated.')
    return
  }
  appearanceSaving.value = true
  appearanceNotice.value = ''
  try {
    await persistUiPreferencePatch(
      {
        client,
        session: session.value,
        permissions: permissions.value,
        signal: controller.signal,
        academy: capabilities.value.academy,
        writable: capabilities.value.writable,
      },
      { theme: value },
    )
    appearanceNotice.value = word('Farbschema gespeichert.', 'Colour scheme saved.')
  } catch {
    appearanceNotice.value = word(
      'Farbschema lokal geändert (Synchronisierung derzeit nicht verfügbar).',
      'Colour scheme updated locally (sync currently unavailable).',
    )
  } finally {
    appearanceSaving.value = false
  }
}
async function chooseProfileLocale(raw: string | undefined) {
  if (raw !== 'de' && raw !== 'en') return
  const next: AppLocale = raw
  appearanceSaving.value = true
  appearanceNotice.value = ''
  try {
    const saved = await setLocale(next)
    appearanceNotice.value = saved
      ? word('Standardsprache gespeichert.', 'Default language saved.')
      : word(
          'Sprache lokal geändert (Synchronisierung derzeit nicht verfügbar).',
          'Language updated locally (sync currently unavailable).',
        )
  } finally {
    appearanceSaving.value = false
  }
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
  } catch (reason) {
    if (signal.aborted) return
    const code = reason instanceof Error ? reason.message : ''
    error.value =
      code === 'profile_conflict'
        ? 'Dein Profil wurde inzwischen geändert. Sichere deinen Entwurf und lade den aktuellen Stand neu.'
        : code === 'profile_invalid'
          ? 'Prüfe deine Eingaben und die Zeitzone.'
          : 'Speichern nicht bestätigt. Bitte prüfe den aktuellen Stand.'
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
const activeTab = ref('profile')
const tabItems = computed(() => [
  { value: 'profile', label: word('Profil', 'Profile') },
  ...(capabilities.value?.edition === 'internal'
    ? [{ value: 'contracts', label: word('Meine Verträge', 'My contracts') }]
    : []),
])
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
        <Button v-if="hasTeachingRole" variant="outline" shape="pill" @click="openPassport">
          <FileJson aria-hidden="true" />{{ word('Qualifikationspass', 'Qualification passport') }}
        </Button>
        <Button v-if="hasTeachingRole" variant="outline" shape="pill" @click="openHistory()">
          <History aria-hidden="true" />{{ word('Verlauf', 'History') }}
        </Button>
        <Button v-if="showPreferences" variant="outline" shape="pill" as-child>
          <NuxtLink to="/calendar"
            ><CalendarDays aria-hidden="true" />{{ word('Verfügbarkeiten', 'Availability') }}</NuxtLink
          >
        </Button>
        <Button variant="tinted" shape="pill" as-child>
          <NuxtLink to="/settings"
            ><SlidersHorizontal aria-hidden="true" />{{ word('Einstellungen', 'Settings') }}</NuxtLink
          >
        </Button>
        <Button variant="outline" shape="pill" as-child>
          <NuxtLink to="/files"
            ><FolderOpen aria-hidden="true" />{{ word('Meine Dateien', 'My files') }}</NuxtLink
          >
        </Button>
      </template>
    </PageHeader>
    <Tabs
      v-model="activeTab"
      :items="tabItems"
      :label="word('Profilbereiche', 'Profile sections')"
      content-class="pt-2"
    >
      <template #profile>
        <div class="grid min-w-0 gap-5">
          <Card
            :accent="completeness.percent === 100 ? 'mint' : 'blue'"
            surface="tinted"
            class="flex flex-wrap items-center justify-between gap-3 rounded-2xl px-4 py-3"
            :aria-label="word('Profil-Vollständigkeit', 'Profile completeness')"
          >
            <div class="flex min-w-0 flex-wrap items-center gap-2.5">
              <span class="text-sm font-semibold">{{
                word('Profil-Vollständigkeit', 'Profile completeness')
              }}</span>
              <Badge :variant="completeness.percent === 100 ? 'success' : 'tone'" class="tabular-nums">
                {{ completeness.percent }} %
              </Badge>
              <span v-if="completeness.missing.length" class="text-xs text-muted-foreground">
                {{ word('Noch offen:', 'Still open:') }} {{ completeness.missing.join(', ') }}
              </span>
              <span v-else class="text-xs text-muted-foreground">{{
                word('Alle Basisangaben hinterlegt.', 'All basic details completed.')
              }}</span>
            </div>
            <div class="flex flex-wrap items-center gap-1.5">
              <Badge
                v-for="item in completeness.checks"
                :key="item.label"
                :variant="item.complete ? 'success' : 'warning'"
                class="tabular-nums"
              >
                <CheckCircle2 v-if="item.complete" aria-hidden="true" class="size-3.5" />
                <CircleDashed v-else aria-hidden="true" class="size-3.5" />
                {{ item.label }}
              </Badge>
            </div>
          </Card>
          <div class="grid min-w-0 items-start gap-6 xl:grid-cols-[minmax(0,1fr)_minmax(0,1fr)]">
            <div class="grid min-w-0 gap-5">
              <Card accent="blue" class="min-w-0 rounded-2xl">
                <ProfileEditor
                  :profile="profile"
                  :busy="saving"
                  :notice="notice"
                  :error="error"
                  @edit="clearNotice"
                  @save="save"
                  @reload="load"
                />
              </Card>
              <ProfileDetailsCard
                v-if="client && session && controller"
                :key="'details-' + profile.id"
                :ctx="{ client, session, permissions, signal: controller.signal }"
              />
              <ProfileAvatar
                v-if="client && session && controller"
                :key="profile.id"
                :ctx="{ client, session, permissions, signal: controller.signal }"
              />
              <ProfilePrivacy
                v-if="client && session && controller"
                :key="profile.id + '-' + profile.phone"
                :ctx="{ client, session, permissions, signal: controller.signal }"
              />
            </div>
            <div class="grid min-w-0 content-start gap-5">
              <Card accent="lilac" class="grid gap-4 rounded-2xl p-5">
                <div class="flex items-start gap-3">
                  <span class="grid size-10 shrink-0 place-items-center rounded-xl bg-tone/15 text-tone">
                    <Palette class="size-5" aria-hidden="true" />
                  </span>
                  <div class="grid gap-0.5">
                    <h3 class="font-display text-base font-semibold tracking-tight">
                      {{ word('Darstellung & Standardsprache', 'Appearance & default language') }}
                    </h3>
                    <p class="text-xs text-muted-foreground">
                      {{
                        word(
                          'Wähle Farbschema und Standardsprache für Portal, Hilfe und Dokumente.',
                          'Choose the colour scheme and default language for the portal, help and documents.',
                        )
                      }}
                    </p>
                  </div>
                </div>
                <div class="grid gap-2">
                  <span class="text-sm font-medium">{{ word('Farbschema', 'Colour scheme') }}</span>
                  <ThemePicker :model-value="theme" @update:model-value="chooseProfileTheme" />
                </div>
                <label class="grid gap-1.5 text-sm font-medium">
                  {{ word('Standardsprache der Website', 'Website default language') }}
                  <Select
                    :model-value="locale"
                    :disabled="appearanceSaving"
                    @update:model-value="chooseProfileLocale"
                  >
                    <option value="de">Deutsch</option>
                    <option value="en">English</option>
                  </Select>
                </label>
                <p v-if="appearanceNotice" role="status" class="text-xs text-muted-foreground">
                  {{ appearanceNotice }}
                </p>
              </Card>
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
      <template #contracts><ContractsWorkspace /></template>
    </Tabs>
    <Dialog
      v-if="passportOpen"
      :open="passportOpen"
      title="Qualifikationspass"
      description="Signierter Stand deiner hinterlegten und bestätigten Qualifikationen."
      class="w-[min(46rem,calc(100%-2rem))]"
      @update:open="!$event && closePassport()"
    >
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
              <span
                >SHA-256: <code>{{ passportData.hash }}</code></span
              >
              <Button
                type="button"
                variant="ghost"
                size="icon"
                class="size-6 shrink-0 rounded-full"
                aria-label="SHA-256-Prüfsumme kopieren"
                @click="copyPassportHash"
              >
                <Check v-if="copiedHash" class="size-3" aria-hidden="true" />
                <Copy v-else class="size-3" aria-hidden="true" />
              </Button>
            </p>
            <p v-if="passportData.data.self_declared.languages.length" class="text-xs text-muted-foreground">
              Sprachen: {{ passportData.data.self_declared.languages.join(', ') }}
            </p>
          </div>
          <div
            v-if="passportData.data.qualifications.length"
            class="flex flex-wrap gap-1.5"
            role="group"
            aria-label="Qualifikationsstatus filtern"
          >
            <Button
              v-for="opt in passportFilterOptions"
              :key="opt.value"
              type="button"
              size="sm"
              shape="pill"
              :variant="passportStatusFilter === opt.value ? 'default' : 'outline'"
              :aria-pressed="passportStatusFilter === opt.value"
              @click="passportStatusFilter = opt.value"
            >
              {{ opt.label }}
            </Button>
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
              <Badge
                :variant="
                  item.status === 'verified' ? 'success' : item.status === 'expired' ? 'danger' : 'warning'
                "
              >
                {{ passportStatusLabels[item.status] }}
              </Badge>
            </li>
          </ul>
        </template>
      </div>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <Button type="button" variant="outline" shape="pill" @click="closePassport">Schließen</Button>
          <ExportButton
            v-if="passportData"
            format="csv"
            :disabled="!filteredPassportQualifications.length"
            @click="exportPassportCsv"
          >
            CSV exportieren
          </ExportButton>
          <Button v-if="passportData" type="button" variant="brand" shape="pill" @click="exportPassportJson">
            <Download class="size-4" aria-hidden="true" />
            JSON exportieren
          </Button>
        </div>
      </template>
    </Dialog>
    <Dialog
      v-if="historyOpen"
      :open="historyOpen"
      title="Qualifikationsverlauf"
      description="Prüf- und Änderungsprotokoll je Thema."
      class="w-[min(42rem,calc(100%-2rem))]"
      @update:open="!$event && closeHistory()"
    >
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
          <Select
            v-model="historyTopicId"
            aria-label="Qualifikation auswählen"
            :disabled="historyLoading"
            @update:model-value="(val) => val && loadHistoryEntries(String(val), false)"
          >
            <option v-for="topic in historyTopics" :key="topic.id" :value="topic.id">
              {{ topic.title }}{{ topic.archived ? ' (archiviert)' : '' }}
            </option>
          </Select>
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
                  <Badge
                    :variant="entry.verified ? 'success' : entry.verified === false ? 'warning' : 'outline'"
                  >
                    {{ historyActionLabels[entry.action] ?? entry.action }}
                  </Badge>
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
          <Alert v-if="historyError && historyItems.length" tone="destructive">
            Weitere Einträge konnten nicht geladen werden.
          </Alert>
          <Button
            v-if="historyMore"
            type="button"
            variant="outline"
            size="sm"
            shape="pill"
            class="justify-self-start"
            :disabled="historyLoading"
            @click="loadHistoryEntries(historyTopicId, true)"
          >
            {{ historyLoading ? 'Wird geladen …' : 'Ältere Einträge laden' }}
          </Button>
        </template>
      </div>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <Button type="button" variant="outline" shape="pill" @click="closeHistory">Schließen</Button>
          <ExportButton v-if="historyItems.length" format="csv" @click="exportHistoryCsv">
            CSV exportieren
          </ExportButton>
          <ExportButton v-if="historyItems.length" format="json" @click="exportHistoryJson">
            JSON exportieren
          </ExportButton>
        </div>
      </template>
    </Dialog>
  </div>
</template>
