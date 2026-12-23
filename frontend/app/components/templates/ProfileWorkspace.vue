<script setup lang="ts">
import { FolderOpen, SlidersHorizontal } from 'lucide-vue-next'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ProfileEditor from '~/components/organisms/ProfileEditor.vue'
import JobPreferences from '~/components/templates/JobPreferences.vue'
import ProfileAvatar from '~/components/templates/ProfileAvatar.vue'
import ProfileDetailsCard from '~/components/templates/ProfileDetailsCard.vue'
import ProfileDocumentsSection from '~/components/templates/ProfileDocumentsSection.vue'
import ProfilePrivacy from '~/components/templates/ProfilePrivacy.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Tabs from '~/components/ui/Tabs.vue'
import ContractsWorkspace from '~/components/templates/ContractsWorkspace.vue'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  hasProfileDocuments,
  readProfile,
  readProfileRoles,
  updateProfile,
  type Profile,
  type ProfileFields,
} from '~/lib/profile'

const client = usePortal()
const { session, permissions } = usePortalAuth()
const { capabilities } = useInstallation()
const roles = shallowRef<string[]>()
const rolesFailed = ref(false)
const profile = shallowRef<Profile>()
const profileFailure = ref(false)
const saving = ref(false)
const notice = ref('')
const error = ref('')
let controller: AbortController | undefined

function clearNotice() {
  error.value = ''
  notice.value = ''
}

async function load() {
  controller?.abort()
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

watch(session, () => void load(), { immediate: true, flush: 'sync' })
onScopeDispose(() => controller?.abort())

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
const showPreferences = computed(
  () =>
    capabilities.value?.edition === 'internal' &&
    Boolean(roles.value?.some((role) => role === 'lecturer' || role === 'senior_lecturer')),
)
const activeTab = ref('profile')
const tabItems = computed(() => [
  { value: 'profile', label: 'Profil' },
  ...(capabilities.value?.edition === 'internal' ? [{ value: 'contracts', label: 'Meine Verträge' }] : []),
])
const showRightColumn = computed(
  () => showPreferences.value || rolesFailed.value || !roles.value || hasProfileDocuments(roles.value),
)
</script>

<template>
  <AsyncState v-if="profileFailure" state="unavailable" @retry="load" />
  <AsyncState v-else-if="!profile" state="loading" />
  <div v-else class="grid min-w-0 gap-6">
    <PageHeader
      accent="blue"
      :level="2"
      eyebrow="Mein Profil"
      title="Profil & Qualifikationen"
      description="Pflege deine persönlichen Angaben, Qualifikationen und Nachweise."
    >
      <template #actions>
        <Button variant="tinted" shape="pill" as-child>
          <NuxtLink to="/settings"><SlidersHorizontal aria-hidden="true" />Einstellungen</NuxtLink>
        </Button>
        <Button variant="outline" shape="pill" as-child>
          <NuxtLink to="/files"><FolderOpen aria-hidden="true" />Meine Dateien</NuxtLink>
        </Button>
      </template>
    </PageHeader>
    <Tabs v-model="activeTab" :items="tabItems" label="Profilbereiche" content-class="pt-2">
      <template #profile>
        <div
          class="grid min-w-0 items-start gap-6"
          :class="showRightColumn ? 'xl:grid-cols-[minmax(0,1fr)_minmax(0,1fr)]' : ''"
        >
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
          <div v-if="showRightColumn" class="grid min-w-0 content-start gap-5">
            <JobPreferences v-if="showPreferences" />
            <AsyncState v-if="rolesFailed" state="unavailable" @retry="load" />
            <AsyncState v-else-if="!roles" state="loading" />
            <ProfileDocumentsSection v-else-if="hasProfileDocuments(roles)" :roles="roles" />
          </div>
        </div>
      </template>
      <template #contracts><ContractsWorkspace /></template>
    </Tabs>
  </div>
</template>
