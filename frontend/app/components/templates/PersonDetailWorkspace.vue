<script setup lang="ts">
import { useRoute, useRuntimeConfig, navigateTo } from '#app'
import type { DropdownMenuItem } from '@nuxt/ui'
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import AsyncState from '~/components/molecules/AsyncState.vue'
import PersonProfileDocuments from '~/components/molecules/PersonProfileDocuments.vue'
import PersonDetailHeader from '~/components/organisms/PersonDetailHeader.vue'
import PersonInternalRating from '~/components/organisms/PersonInternalRating.vue'
import PeopleEvidence from '~/components/templates/PeopleEvidence.vue'
import { usePersonProfileDocuments } from '~/composables/people/usePersonProfileDocuments'
import { usePersonRating } from '~/composables/people/usePersonRating'
import { useClipboardCopy } from '~/composables/useClipboardCopy'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { deletionAccess } from '~/lib/entity-removal'
import { editProfileAllowed } from '~/lib/managed-account'
import { readAccounts, type Person } from '~/lib/people-directory'
import { evidenceAllowed, type PeopleContext, type PersonDetails } from '~/lib/people-details'
import { readProfileRoles } from '~/lib/profile'
import { canManageTakeover } from '~/lib/takeover'
import { portalCardClass } from '~/lib/tones'

const TakeoverExemption = defineAsyncComponent(() => import('~/components/templates/TakeoverExemption.vue'))
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)
const PeopleManaged = defineAsyncComponent(() => import('~/components/templates/PeopleManaged.vue'))

const route = useRoute()
const config = useRuntimeConfig().public
const client = usePortal()
const { session, permissions } = usePortalAuth()
const ctx = shallowRef<PeopleContext>()
const user = shallowRef<string>()
const person = shallowRef<Person>()
const accountPerson = shallowRef<Person>()
const loadedName = ref('')
const loadedDetails = shallowRef<PersonDetails>()
const canDeleteAccount = ref(false)
const deleteDialogOpen = ref(false)
const profileDialogOpen = ref(false)
const profileBusy = ref(false)
const evidenceReloadKey = ref(0)

const { copiedKey, copy } = useClipboardCopy()
const copiedId = computed(() => copiedKey.value === 'id')
const copyIdValue = computed(() => accountPerson.value?.luminovia_user_id ?? user.value ?? '')
function copyId() {
  if (!copyIdValue.value) return
  void copy(copyIdValue.value, 'id')
}

const isSelf = computed(() => Boolean(user.value && user.value === session.value?.user.id))
const {
  ratingOpen,
  ratingLoading,
  ratingSaving,
  ratingError,
  ratingFeedback,
  ratingData,
  ratingDraftStars,
  ratingDraftComment,
  ratingChanged,
  resetRating,
  loadPersonRating,
  onRatingToggle,
  savePersonRating,
} = usePersonRating({
  getContext: () => ctx.value,
  getUserId: () => user.value,
  isSelf: () => isSelf.value,
})
const { downloading, downloadError, profileCertificates, resetDocuments, downloadProfileFile } =
  usePersonProfileDocuments({
    getContext: () => ctx.value,
    getOwnerId: () => user.value,
    getDetails: () => loadedDetails.value,
    getConfig: () => config,
  })

const PEOPLE_DIRECTORY_PERMISSIONS = [
  'users.manage',
  'courses.manage',
  'jobs.manage',
  'organisations.manage',
] as const
const hasPeopleDirectoryPermission = computed(() =>
  PEOPLE_DIRECTORY_PERMISSIONS.some((permission) => permissions.value.includes(permission)),
)
const { roles: sessionRoles } = useSessionRoles(
  () => Boolean(session.value?.user.id) && !hasPeopleDirectoryPermission.value,
)
const canBrowsePeople = computed(
  () =>
    hasPeopleDirectoryPermission.value ||
    sessionRoles.value.some((role) => role === 'admin' || role === 'owner' || role === 'management') ||
    Boolean(ctx.value?.roles.some((role) => role === 'admin' || role === 'owner' || role === 'management')),
)
const canShowRating = computed(
  () =>
    isSelf.value ||
    permissions.value.includes('users.manage') ||
    Boolean(ctx.value?.roles.some((role) => role === 'admin' || role === 'owner' || role === 'management')),
)
const canShowAccountEvidence = computed(() =>
  Boolean(ctx.value && accountPerson.value && evidenceAllowed(ctx.value, accountPerson.value)),
)
const canEditProfile = computed(() =>
  Boolean(ctx.value && accountPerson.value && editProfileAllowed(ctx.value, accountPerson.value)),
)
const canDeleteThisAccount = computed(() => {
  if (!canDeleteAccount.value || isSelf.value || !user.value) return false
  const targetRoles = accountPerson.value?.account?.roles
  if (!targetRoles || ctx.value?.roles.some((role) => role === 'admin' || role === 'owner')) return true
  return !targetRoles.some((role) => role === 'admin' || role === 'owner' || role === 'management')
})

const manageItems = computed<DropdownMenuItem[][]>(() => {
  if (!permissions.value.includes('users.manage') || !user.value) return []
  const primary: DropdownMenuItem[] = []
  if (canEditProfile.value) {
    primary.push({
      label: 'Kontoprofil bearbeiten',
      icon: 'i-lucide-pencil',
      onSelect: () => onManageSelect('profile'),
    })
  }
  if (permissions.value.includes('contracts.manage')) {
    primary.push({
      label: 'Verträge verwalten',
      icon: 'i-lucide-file-signature',
      onSelect: () => onManageSelect('contracts'),
    })
  }
  primary.push({
    label: 'Konto & Rollen verwalten',
    icon: 'i-lucide-user-cog',
    onSelect: () => onManageSelect('account'),
  })
  const groups: DropdownMenuItem[][] = [primary]
  if (canDeleteThisAccount.value) {
    groups.push([
      {
        label: 'Account endgültig löschen',
        icon: 'i-lucide-trash-2',
        color: 'error',
        onSelect: () => onManageSelect('delete'),
      },
    ])
  }
  return groups
})

watch(
  [() => session.value?.user.id, permissions, () => route.fullPath],
  (_, __, cleanup) => {
    const controller = new AbortController()
    cleanup(() => controller.abort())
    ctx.value = undefined
    person.value = undefined
    accountPerson.value = undefined
    loadedName.value = ''
    loadedDetails.value = undefined
    resetDocuments()
    canDeleteAccount.value = false
    deleteDialogOpen.value = false
    profileDialogOpen.value = false
    profileBusy.value = false
    resetRating()
    user.value = z.uuid().safeParse('id' in route.params ? route.params.id : undefined).data
    if (!session.value || !client || !user.value) return
    if (
      route.query.expertise === '1' &&
      permissions.value.includes('users.manage') &&
      permissions.value.includes('qualifications.verify')
    ) {
      void navigateTo({ path: '/admin/accounts', query: { user: user.value } }, { replace: true })
      return
    }
    const nextCtx: PeopleContext = {
      client,
      session: session.value,
      permissions: permissions.value,
      roles: [],
      signal: controller.signal,
    }
    ctx.value = nextCtx
    person.value = {
      id: user.value,
      display_name: 'Profil',
      bio_de: null,
      bio_en: null,
      country: '',
      luminovia_user_id: null,
    }
    if (permissions.value.includes('users.manage')) {
      void readProfileRoles(client, session.value, controller.signal)
        .then((roles) => {
          if (controller.signal.aborted || ctx.value !== nextCtx) return
          const updatedCtx: PeopleContext = { ...nextCtx, roles }
          ctx.value = updatedCtx
          const targetId = user.value
          if (targetId) {
            void readAccounts(client, nextCtx.session, targetId, 0, controller.signal)
              .then((page) => {
                const account = page.rows.find((row) => row.id === targetId)
                if (account && !controller.signal.aborted && ctx.value === updatedCtx) {
                  accountPerson.value = account
                }
              })
              .catch(() => {
                // Without account access the read-only profile view stays in place.
              })
          }
          if (
            permissions.value.includes('users.roles.manage') ||
            roles.some((role) => role === 'admin' || role === 'owner' || role === 'management')
          ) {
            void deletionAccess(updatedCtx)
              .then((info) => {
                if (!controller.signal.aborted && ctx.value === updatedCtx) {
                  canDeleteAccount.value = info.kinds.includes('account')
                }
              })
              .catch(() => {
                if (!controller.signal.aborted && ctx.value === updatedCtx) {
                  canDeleteAccount.value = false
                }
              })
          }
        })
        .catch(() => {
          // Optional role lookup gates admin-only controls without blocking profile evidence.
        })
    }
  },
  { immediate: true, flush: 'sync' },
)

function onLoaded(details: PersonDetails) {
  loadedDetails.value = details
  if (details.display_name) loadedName.value = details.display_name
}

function onManageSelect(key: string) {
  if (!user.value) return
  switch (key) {
    case 'profile':
      profileDialogOpen.value = true
      return
    case 'contracts':
      void navigateTo({ path: '/admin/contracts', query: { user: user.value } })
      return
    case 'account':
      void navigateTo({ path: '/admin/accounts', query: { user: user.value } })
      return
    case 'delete':
      deleteDialogOpen.value = true
      return
  }
}

function onProfileDialogToggle(open: boolean) {
  if (!open && profileBusy.value) return
  profileDialogOpen.value = open
}

async function onProfileSaved() {
  profileDialogOpen.value = false
  evidenceReloadKey.value++
  const active = ctx.value
  const targetId = user.value
  if (!active || !targetId || !client || active.signal.aborted) return
  try {
    const page = await readAccounts(client, active.session, targetId, 0, active.signal)
    const account = page.rows.find((row) => row.id === targetId)
    if (account && !active.signal.aborted && ctx.value === active) {
      accountPerson.value = account
      if (account.display_name) loadedName.value = account.display_name
    }
  } catch {
    // Keep the previously loaded view if refresh fails after save.
  }
}

function onAccountDeleted() {
  deleteDialogOpen.value = false
  void navigateTo('/admin/accounts')
}
</script>
<template>
  <div v-if="ctx && user && person" class="mx-auto grid min-w-0 max-w-5xl gap-4">
    <PersonDetailHeader
      :title="loadedName || accountPerson?.display_name || 'Profil'"
      :copied-id="copiedId"
      :can-browse-people="canBrowsePeople"
      :is-self="isSelf"
      :user-id="user"
      :manage-items="manageItems"
      :can-edit-profile="canEditProfile"
      :can-delete-this-account="canDeleteThisAccount"
      @copy-id="copyId"
      @edit-profile="profileDialogOpen = true"
      @delete-account="deleteDialogOpen = true"
    />
    <TakeoverExemption
      v-if="canManageTakeover(ctx.roles, ctx.permissions, 'lecturer') && !isSelf"
      :ctx="ctx"
      kind="lecturer"
      :id="user"
      silent-denied
    />
    <UCard :class="portalCardClass({ accent: 'mint' })" class="overflow-hidden" :ui="{ body: 'p-0' }">
      <PeopleEvidence
        :ctx="ctx"
        :person="person"
        :reload-key="evidenceReloadKey"
        hide-heading
        hide-documents
        @loaded="onLoaded"
      />
    </UCard>
    <PersonProfileDocuments
      v-if="loadedDetails && !canShowAccountEvidence"
      :cv="loadedDetails.cv"
      :certificates="profileCertificates"
      :downloading="downloading"
      :download-error="downloadError"
      @download="downloadProfileFile"
    />
    <UCard
      v-if="canShowAccountEvidence && accountPerson"
      :class="portalCardClass({ accent: 'mint' })"
      class="overflow-hidden"
      :ui="{ body: 'p-0' }"
    >
      <div class="border-b border-hairline px-5 py-4">
        <h3 class="font-display font-semibold">Dokumente &amp; Qualifikationsnachweise</h3>
      </div>
      <PeopleEvidence :ctx="ctx" :person="accountPerson" :reload-key="evidenceReloadKey" hide-heading />
    </UCard>
    <PersonInternalRating
      v-if="canShowRating"
      v-model:draft-comment="ratingDraftComment"
      :open="ratingOpen"
      :loading="ratingLoading"
      :saving="ratingSaving"
      :error="ratingError"
      :feedback="ratingFeedback"
      :is-self="isSelf"
      :rating-data="ratingData"
      :draft-stars="ratingDraftStars"
      :rating-changed="ratingChanged"
      @update:open="onRatingToggle"
      @update:draft-stars="ratingDraftStars = $event"
      @retry="loadPersonRating"
      @save="savePersonRating"
    />
    <UModal
      :open="Boolean(accountPerson && profileDialogOpen)"
      title="Kontoprofil bearbeiten"
      description="Profilangaben, Kontaktdaten, Kurzprofil, Sprachen und Zeitzone dieses Kontos anpassen."
      :dismissible="!profileBusy"
      :ui="{ content: 'w-[min(42rem,calc(100%-2rem))] sm:max-w-none' }"
      @update:open="onProfileDialogToggle"
    >
      <template #body>
        <PeopleManaged
          v-if="accountPerson && profileDialogOpen"
          :ctx="ctx"
          :person="accountPerson"
          in-dialog
          @busy="profileBusy = $event"
          @saved="onProfileSaved"
          @cancel="profileDialogOpen = false"
        />
      </template>
    </UModal>
    <PermanentDeletionDialog
      v-if="deleteDialogOpen"
      :open="deleteDialogOpen"
      :ctx="ctx"
      kind="account"
      :target-id="user"
      :target-label="loadedName || accountPerson?.display_name || user"
      @update:open="deleteDialogOpen = $event"
      @deleted="onAccountDeleted"
    />
  </div>
  <AsyncState v-else state="denied" />
</template>
