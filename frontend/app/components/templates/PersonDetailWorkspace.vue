<script setup lang="ts">
import { useRoute, useRuntimeConfig, navigateTo } from '#app'
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import {
  ArrowLeft,
  Download,
  FileSignature,
  FileText,
  MessageSquare,
  MoreHorizontal,
  Pencil,
  Trash2,
  UserCog,
} from 'lucide-vue-next'
import { z } from 'zod'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import PeopleEvidence from '~/components/templates/PeopleEvidence.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Dialog from '~/components/ui/Dialog.vue'
import DropdownMenu, { type MenuActionItem } from '~/components/ui/DropdownMenu.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { downloadDocument } from '~/lib/document-download'
import { deletionAccess } from '~/lib/entity-removal'
import { editProfileAllowed } from '~/lib/managed-account'
import { readAccounts, type Person } from '~/lib/people-directory'
import { evidenceAllowed, type PeopleContext, type PersonDetails } from '~/lib/people-details'
import { readProfileRoles } from '~/lib/profile'
import { canManageTakeover } from '~/lib/takeover'

const TakeoverExemption = defineAsyncComponent(() => import('~/components/templates/TakeoverExemption.vue'))
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)
const PeopleManaged = defineAsyncComponent(() => import('~/components/templates/PeopleManaged.vue'))

type ProfileDocumentRef = { id: string; current_version_id: string; name: string }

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
const downloading = ref('')
const downloadError = ref('')
const canDeleteAccount = ref(false)
const deleteDialogOpen = ref(false)
const profileDialogOpen = ref(false)
const profileBusy = ref(false)
const isSelf = computed(() => Boolean(user.value && user.value === session.value?.user.id))

const profileCertificates = computed<ProfileDocumentRef[]>(() => {
  const value = loadedDetails.value
  if (!value || !('certificates' in value) || !Array.isArray(value.certificates)) return []
  const items: unknown[] = value.certificates
  return items.filter(
    (item): item is ProfileDocumentRef =>
      typeof item === 'object' &&
      item !== null &&
      'id' in item &&
      typeof item.id === 'string' &&
      'current_version_id' in item &&
      typeof item.current_version_id === 'string' &&
      'name' in item &&
      typeof item.name === 'string',
  )
})

const manageItems = computed<MenuActionItem[]>(() => {
  if (!permissions.value.includes('users.manage') || !user.value) return []
  const items: MenuActionItem[] = []
  if (ctx.value && accountPerson.value && editProfileAllowed(ctx.value, accountPerson.value)) {
    items.push({ key: 'profile', label: 'Kontoprofil bearbeiten', icon: Pencil })
  }
  if (permissions.value.includes('contracts.manage')) {
    items.push({ key: 'contracts', label: 'Verträge verwalten', icon: FileSignature })
  }
  items.push({ key: 'account', label: 'Konto & Rollen verwalten', icon: UserCog })
  if (canDeleteAccount.value && !isSelf.value) {
    items.push({
      key: 'delete',
      label: 'Account endgültig löschen',
      icon: Trash2,
      destructive: true,
      separatorBefore: true,
    })
  }
  return items
})

watch(
  [session, permissions, () => route.fullPath],
  (_, __, cleanup) => {
    const controller = new AbortController()
    cleanup(() => controller.abort())
    ctx.value = undefined
    person.value = undefined
    accountPerson.value = undefined
    loadedName.value = ''
    loadedDetails.value = undefined
    downloading.value = ''
    downloadError.value = ''
    canDeleteAccount.value = false
    deleteDialogOpen.value = false
    profileDialogOpen.value = false
    profileBusy.value = false
    user.value = z.uuid().safeParse(route.params.id).data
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
                if (
                  account &&
                  !controller.signal.aborted &&
                  ctx.value === updatedCtx &&
                  evidenceAllowed(updatedCtx, account)
                ) {
                  accountPerson.value = account
                }
              })
              .catch(() => {
                // Without account access the read-only profile view stays in place.
              })
          }
          if (roles.some((role) => role === 'admin' || role === 'owner' || role === 'management')) {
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

async function downloadProfileFile(file: { id: string; current_version_id: string }) {
  const active = ctx.value
  const ownerId = user.value
  if (!active || !ownerId || active.signal.aborted || downloading.value) return
  downloading.value = file.id
  downloadError.value = ''
  try {
    await downloadDocument({
      ...active,
      config,
      documentId: file.id,
      ownerId,
      expectedVersionId: file.current_version_id,
    })
  } catch {
    if (!active.signal.aborted) downloadError.value = file.id
  } finally {
    if (!active.signal.aborted) downloading.value = ''
  }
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
    <PageHeader
      :title="loadedName || accountPerson?.display_name || 'Profil'"
      eyebrow="Personen"
      accent="mint"
      :level="2"
    >
      <template #actions>
        <Button as-child variant="outline" size="sm" shape="pill">
          <NuxtLink to="/people">
            <ArrowLeft class="size-4" aria-hidden="true" />
            Zurück zu Personen
          </NuxtLink>
        </Button>
        <Button v-if="!isSelf" as-child variant="brand" size="sm" shape="pill">
          <NuxtLink :to="{ path: '/chat', query: { contact: user } }">
            <MessageSquare class="size-4" aria-hidden="true" />
            Nachricht senden
          </NuxtLink>
        </Button>
        <DropdownMenu v-if="manageItems.length" :items="manageItems" @select="onManageSelect">
          <template #trigger>
            <Button variant="outline" size="sm" shape="pill" aria-label="Verwalten">
              <MoreHorizontal class="size-4" aria-hidden="true" />
              Verwalten
            </Button>
          </template>
        </DropdownMenu>
      </template>
    </PageHeader>
    <TakeoverExemption
      v-if="canManageTakeover(ctx.roles, ctx.permissions, 'lecturer') && !isSelf"
      :ctx="ctx"
      kind="lecturer"
      :id="user"
      silent-denied
    />
    <Card accent="mint" class="overflow-hidden rounded-2xl p-0">
      <PeopleEvidence :ctx="ctx" :person="person" hide-heading hide-documents @loaded="onLoaded" />
    </Card>
    <div v-if="loadedDetails && !accountPerson" class="grid min-w-0 gap-4 md:grid-cols-2">
      <Card accent="mint" class="grid min-w-0 content-start gap-3 rounded-2xl p-5">
        <h3 class="font-display font-semibold">Lebenslauf</h3>
        <div v-if="loadedDetails.cv" class="flex min-w-0 flex-wrap items-center justify-between gap-3">
          <div class="flex min-w-0 items-center gap-2">
            <FileText class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
            <span class="min-w-0 wrap-anywhere text-sm">{{ loadedDetails.cv.name }}</span>
          </div>
          <Button
            variant="outline"
            size="sm"
            shape="pill"
            :disabled="!!downloading"
            @click="downloadProfileFile(loadedDetails.cv)"
          >
            <Download class="size-4" aria-hidden="true" />
            Lebenslauf herunterladen
          </Button>
        </div>
        <p v-else class="text-sm text-muted-foreground">Kein Lebenslauf hinterlegt.</p>
      </Card>
      <Card accent="mint" class="grid min-w-0 content-start gap-3 rounded-2xl p-5">
        <h3 class="font-display font-semibold">Qualifikationsnachweise / Zertifikate</h3>
        <ul v-if="profileCertificates.length" class="divide-y divide-hairline">
          <li
            v-for="cert in profileCertificates"
            :key="cert.id"
            class="flex min-w-0 flex-wrap items-center justify-between gap-3 py-2 first:pt-0 last:pb-0"
          >
            <div class="flex min-w-0 items-center gap-2">
              <FileText class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
              <span class="min-w-0 wrap-anywhere text-sm">{{ cert.name }}</span>
            </div>
            <Button
              variant="outline"
              size="sm"
              shape="pill"
              :aria-label="cert.name + ' herunterladen'"
              :disabled="!!downloading"
              @click="downloadProfileFile(cert)"
            >
              <Download class="size-4" aria-hidden="true" />
              Herunterladen
            </Button>
          </li>
        </ul>
        <p v-else class="text-sm text-muted-foreground">Keine Zertifikate hinterlegt.</p>
      </Card>
      <Alert v-if="downloadError" tone="destructive" class="md:col-span-2">
        Download fehlgeschlagen. Öffne das Profil erneut.
      </Alert>
    </div>
    <Card v-if="accountPerson" accent="mint" class="overflow-hidden rounded-2xl p-0">
      <div class="border-b border-hairline px-5 py-4">
        <h3 class="font-display font-semibold">Dokumente &amp; Qualifikationsnachweise</h3>
      </div>
      <PeopleEvidence :ctx="ctx" :person="accountPerson" hide-heading />
    </Card>
    <Dialog
      v-if="accountPerson && profileDialogOpen"
      :open="profileDialogOpen"
      title="Kontoprofil bearbeiten"
      description="Anzeigename, Sprache und Zeitzone dieses Kontos anpassen."
      class="w-[min(42rem,calc(100%-2rem))]"
      @update:open="onProfileDialogToggle"
    >
      <PeopleManaged
        :ctx="ctx"
        :person="accountPerson"
        @busy="profileBusy = $event"
        @saved="onProfileSaved"
      />
    </Dialog>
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
