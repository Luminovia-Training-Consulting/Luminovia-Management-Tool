<script setup lang="ts">
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useToast } from '#imports'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ProfileEditor from '~/components/organisms/ProfileEditor.vue'
import ProfileWorkspaceHeaderActions from '~/components/organisms/ProfileWorkspaceHeaderActions.vue'
import ProfileWorkspaceHistoryModal from '~/components/organisms/ProfileWorkspaceHistoryModal.vue'
import ProfileWorkspaceOverviewCard from '~/components/organisms/ProfileWorkspaceOverviewCard.vue'
import ProfileWorkspacePassportModal from '~/components/organisms/ProfileWorkspacePassportModal.vue'
import ProfileDetailsCard from '~/components/templates/ProfileDetailsCard.vue'
import { useProfilePassport } from '~/composables/profile/useProfilePassport'
import { useProfileQualificationHistory } from '~/composables/profile/useProfileQualificationHistory'
import { useInstallation } from '~/composables/useInstallation'
import { useLocale } from '~/composables/useLocale'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useProfileAvatar } from '~/composables/useProfileAvatar'
import {
  hasProfileDocuments,
  readProfile,
  readProfileRoles,
  updateProfile,
  updateProfileDisplayName,
  type Profile,
  type ProfileFields,
} from '~/lib/profile'
import { portalCardClass } from '~/lib/tones'
import { hasTeachingRole as hasRealTeachingRole } from '../../../shared/auth/internal-capabilities'

const JobPreferences = defineAsyncComponent(() => import('~/components/templates/JobPreferences.vue'))
const ProfileAvatar = defineAsyncComponent(() => import('~/components/templates/ProfileAvatar.vue'))
const ProfileDocumentsSection = defineAsyncComponent(
  () => import('~/components/templates/ProfileDocumentsSection.vue'),
)
const ProfilePrivacy = defineAsyncComponent(() => import('~/components/templates/ProfilePrivacy.vue'))
const ContractsWorkspace = defineAsyncComponent(() => import('~/components/templates/ContractsWorkspace.vue'))
const ProfileOutlookCard = defineAsyncComponent(() => import('./ProfileOutlookCard.vue'))

const client = usePortal()
const { session, permissions } = usePortalAuth()
const { capabilities } = useInstallation()
const { locale, word } = useLocale()
const profileAvatar = useProfileAvatar()
const toast = useToast()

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

const avatarDialogOpen = ref(false)
const roles = shallowRef<string[]>()
const rolesFailed = ref(false)
const profile = shallowRef<Profile>()
const profileFailure = ref(false)
const saving = ref(false)
const notice = ref('')
const error = ref('')
let controller: AbortController | undefined

const qualRoles = ['lecturer', 'senior_lecturer', 'admin', 'owner', 'management']
const isOperational = computed(() => Boolean(roles.value && hasProfileDocuments(roles.value)))
const isNameOnly = computed(() => !isOperational.value)
const isRealLecturer = computed(() => hasRealTeachingRole(roles.value))
const isInternal = computed(() => capabilities.value?.edition === 'internal')
const showOutlook = computed(() => isInternal.value && isRealLecturer.value)
const hasQualificationRole = computed(() => Boolean(roles.value?.some((r) => qualRoles.includes(r))))
const hasContractsTab = computed(
  () => isInternal.value && Boolean(roles.value?.some((r) => r === 'client' || qualRoles.includes(r))),
)
const showPreferences = computed(
  () => isInternal.value && Boolean(roles.value?.some((r) => r === 'lecturer' || r === 'senior_lecturer')),
)

const passport = useProfilePassport({
  profile,
  isRealLecturer,
  locale,
  getSignal: () => controller?.signal,
})
const history = useProfileQualificationHistory({
  profile,
  roles,
  getSignal: () => controller?.signal,
})

function clearNotice() {
  error.value = ''
  notice.value = ''
}

async function load() {
  controller?.abort()
  passport.closePassport()
  history.closeHistory()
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
onScopeDispose(() => controller?.abort())

async function save(fields: ProfileFields) {
  const signal = controller?.signal
  if (
    !signal ||
    signal.aborted ||
    saving.value ||
    !profile.value ||
    !roles.value ||
    !client ||
    !session.value
  ) {
    return
  }
  saving.value = true
  clearNotice()
  try {
    const saved = hasProfileDocuments(roles.value)
      ? await updateProfile(client, session.value, profile.value, fields, signal)
      : {
          ...profile.value,
          display_name: await updateProfileDisplayName(client, session.value, fields.name, signal),
        }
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

const profileInitials = computed(() => {
  const source = (profile.value?.display_name || session.value?.user.email || '?').trim()
  const parts = source.split(/\s+/).filter(Boolean)
  if (parts.length >= 2) return `${parts[0]![0] ?? ''}${parts[1]![0] ?? ''}`.toUpperCase()
  return source.slice(0, 2).toUpperCase()
})

const completeness = computed(() => {
  const current = profile.value
  if (!current) {
    return { percent: 0, checks: [] as { label: string; complete: boolean }[], missing: [] as string[] }
  }
  const checks = [
    { label: word('Anzeigename', 'Display name'), complete: Boolean(current.display_name.trim()) },
    ...(isNameOnly.value
      ? []
      : [
          { label: word('Zeitzone', 'Time zone'), complete: Boolean(current.time_zone?.trim()) },
          { label: word('Telefon', 'Phone'), complete: Boolean(current.phone?.trim()) },
        ]),
    { label: word('E-Mail', 'Email'), complete: Boolean(session.value?.user.email?.trim()) },
  ]
  const done = checks.filter((item) => item.complete).length
  return {
    percent: Math.round((done / checks.length) * 100),
    checks,
    missing: checks.filter((item) => !item.complete).map((item) => item.label),
  }
})

const activeTab = ref('profile')
const tabItems = computed(() => [
  { value: 'profile', slot: 'profile', label: word('Profil', 'Profile') },
  ...(hasContractsTab.value
    ? [{ value: 'contracts', slot: 'contracts', label: word('Meine Verträge', 'My contracts') }]
    : []),
])
watch(tabItems, (items) => {
  if (!items.some((item) => item.value === activeTab.value)) activeTab.value = 'profile'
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
        <ProfileWorkspaceHeaderActions
          :is-real-lecturer="isRealLecturer"
          :has-qualification-role="hasQualificationRole"
          :show-preferences="showPreferences"
          :is-operational="isOperational"
          :passport-label="word('Qualifikationspass', 'Qualification passport')"
          :history-label="word('Verlauf', 'History')"
          :availability-label="word('Verfügbarkeiten', 'Availability')"
          :settings-label="word('Einstellungen', 'Settings')"
          :files-label="word('Meine Dateien', 'My files')"
          @open-passport="passport.openPassport()"
          @open-history="history.openHistory()"
        />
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
          <ProfileWorkspaceOverviewCard
            :display-name="profile.display_name || session?.user.email || word('Mein Profil', 'My profile')"
            :email="session?.user.email"
            :avatar-url="profileAvatar.url.value"
            :initials="profileInitials"
            :is-operational="isOperational"
            :roles="roles"
            :role-labels="roleLabels"
            :completeness="completeness"
            :overview-label="word('Profilübersicht', 'Profile overview')"
            :edit-avatar-label="word('Profilbild bearbeiten', 'Edit profile picture')"
            :avatar-alt="profile.display_name || word('Profilbild', 'Profile picture')"
            :completeness-label="word('Profil-Vollständigkeit', 'Profile completeness')"
            :still-open-label="word('Noch offen:', 'Still open:')"
            :completed-label="word('Alle Basisangaben hinterlegt.', 'All basic details completed.')"
            @edit-avatar="avatarDialogOpen = true"
          />
          <div class="grid min-w-0 items-start gap-6 xl:grid-cols-[minmax(0,1fr)_minmax(0,1fr)]">
            <div class="grid min-w-0 gap-5">
              <UCard :class="portalCardClass({ accent: 'blue' })">
                <AsyncState v-if="rolesFailed" state="unavailable" @retry="load" />
                <AsyncState v-else-if="!roles" state="loading" />
                <ProfileEditor
                  v-else
                  :profile="profile"
                  :busy="saving"
                  :name-only="isNameOnly"
                  :notice="notice"
                  :error="error"
                  @edit="clearNotice"
                  @save="save"
                  @reload="load"
                />
              </UCard>
              <ProfileDetailsCard
                v-if="isOperational && client && session && controller"
                :key="'details-' + profile.id"
                :ctx="{ client, session, permissions, signal: controller.signal }"
                :show-teaching-experience="hasQualificationRole"
              />
              <ProfilePrivacy
                v-if="isOperational && client && session && controller"
                :key="profile.id"
                :phone="profile.phone"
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
                @open-history="history.openHistory($event)"
              />
            </div>
          </div>
          <ProfileOutlookCard
            v-if="showOutlook && client && session && controller"
            :key="'outlook-' + profile.id"
            :ctx="{ client, session, permissions, signal: controller.signal }"
            :zone="profile.time_zone || 'UTC'"
          />
        </div>
      </template>
      <template #contracts><ContractsWorkspace embedded /></template>
    </UTabs>
    <UModal
      v-if="isOperational && client && session && controller"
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
        <ProfileAvatar
          v-if="avatarDialogOpen"
          :key="profile.id"
          :ctx="{ client, session, permissions, signal: controller.signal }"
        />
      </template>
    </UModal>
    <ProfileWorkspacePassportModal
      v-if="passport.passportOpen.value"
      v-model:status-filter="passport.passportStatusFilter.value"
      :open="passport.passportOpen.value"
      :loading="passport.passportLoading.value"
      :error="passport.passportError.value"
      :passport-data="passport.passportData.value"
      :fallback-name="profile.display_name"
      :copied-hash="passport.copiedHash.value"
      :filtered-qualifications="passport.filteredPassportQualifications.value"
      @close="passport.closePassport()"
      @retry="passport.openPassport()"
      @copy-hash="passport.copyPassportHash()"
      @export-csv="passport.exportPassportCsv()"
      @export-json="passport.exportPassportJson()"
    />
    <ProfileWorkspaceHistoryModal
      v-if="history.historyOpen.value"
      :open="history.historyOpen.value"
      :topics-loading="history.historyTopicsLoading.value"
      :has-topics="Boolean(history.historyTopics.value.length)"
      :topic-id="history.historyTopicId.value"
      :topic-items="history.historyTopicItems.value"
      :items="history.historyItems.value"
      :loading="history.historyLoading.value"
      :has-more="history.historyMore.value"
      :error="history.historyError.value"
      @close="history.closeHistory()"
      @retry-topics="history.openHistory(history.historyTopicId.value || undefined)"
      @retry-entries="history.loadHistoryEntries(history.historyTopicId.value, false)"
      @select-topic="history.onHistoryTopicChange"
      @load-more="history.loadHistoryEntries(history.historyTopicId.value, true)"
      @export-csv="history.exportHistoryCsv()"
      @export-json="history.exportHistoryJson()"
    />
  </div>
</template>
