<script setup lang="ts">
import { useRoute, useRuntimeConfig, navigateTo } from '#app'
import type { DropdownMenuItem } from '@nuxt/ui'
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import PageHeader from '~/components/atoms/PageHeader.vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import PeopleEvidence from '~/components/templates/PeopleEvidence.vue'
import { useClipboardCopy } from '~/composables/useClipboardCopy'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { downloadDocument } from '~/lib/document-download'
import { deletionAccess } from '~/lib/entity-removal'
import { editProfileAllowed } from '~/lib/managed-account'
import { sessionRequest } from '~/lib/order-request'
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

type ProfileDocumentRef = { id: string; current_version_id: string; name: string }

const receivedRatingSchema = z.object({
  id: z.string(),
  stars: z.number().int().min(1).max(5),
  comment: z.string(),
})
const personRatingSchema = z.union([
  z.null(),
  z.object({
    stars: z.number().int().min(1).max(5).nullable(),
    comment: z.string(),
    received: z.array(receivedRatingSchema).optional(),
  }),
])
const savedRatingSchema = z.object({
  stars: z.number().int().min(1).max(5),
  comment: z.string(),
})
type PersonRatingState = z.infer<typeof personRatingSchema>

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
const evidenceReloadKey = ref(0)
const ratingOpen = ref(false)
const ratingLoaded = ref(false)
const ratingLoading = ref(false)
const ratingSaving = ref(false)
const ratingError = ref<'denied' | 'unavailable'>()
const ratingFeedback = ref<{ tone: 'success' | 'destructive'; text: string }>()
const ratingData = shallowRef<PersonRatingState>()
const ratingDraftStars = ref<number>(0)
const ratingDraftComment = ref('')
const { copiedKey, copy } = useClipboardCopy()
const copiedId = computed(() => copiedKey.value === 'id')
const copyIdValue = computed(() => accountPerson.value?.luminovia_user_id ?? user.value ?? '')
function copyId() {
  if (!copyIdValue.value) return
  void copy(copyIdValue.value, 'id')
}
const isSelf = computed(() => Boolean(user.value && user.value === session.value?.user.id))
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
const ratingChanged = computed(() => {
  const current = ratingData.value
  if (!current || ratingDraftStars.value < 1 || ratingDraftStars.value > 5) return false
  return (
    current.stars !== ratingDraftStars.value || current.comment.trim() !== ratingDraftComment.value.trim()
  )
})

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
    downloading.value = ''
    downloadError.value = ''
    canDeleteAccount.value = false
    deleteDialogOpen.value = false
    profileDialogOpen.value = false
    profileBusy.value = false
    ratingOpen.value = false
    ratingLoaded.value = false
    ratingLoading.value = false
    ratingSaving.value = false
    ratingError.value = undefined
    ratingFeedback.value = undefined
    ratingData.value = undefined
    ratingDraftStars.value = 0
    ratingDraftComment.value = ''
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

async function loadPersonRating() {
  const active = ctx.value
  const targetId = user.value
  if (!active || !targetId || active.signal.aborted || ratingLoading.value) return
  ratingLoading.value = true
  ratingError.value = undefined
  ratingFeedback.value = undefined
  try {
    const raw = await sessionRequest(
      active.client,
      active.session,
      'person_rating',
      { p_person_id: targetId },
      active.signal,
    )
    if (active.signal.aborted || user.value !== targetId) return
    const parsed = personRatingSchema.parse(raw)
    ratingData.value = parsed
    ratingLoaded.value = true
    if (parsed && !isSelf.value) {
      ratingDraftStars.value = parsed.stars ?? 0
      ratingDraftComment.value = parsed.comment
    }
  } catch (cause) {
    if (active.signal.aborted || user.value !== targetId) return
    const status =
      typeof cause === 'object' && cause !== null && 'status' in cause ? Number(cause.status) : undefined
    const code = typeof cause === 'object' && cause !== null && 'code' in cause ? String(cause.code) : ''
    ratingError.value = status === 401 || status === 403 || code === '42501' ? 'denied' : 'unavailable'
  } finally {
    if (!active.signal.aborted) ratingLoading.value = false
  }
}

function onRatingToggle(open: boolean) {
  ratingOpen.value = open
  if (open && !ratingLoaded.value && !ratingLoading.value) void loadPersonRating()
}

async function savePersonRating() {
  const active = ctx.value
  const targetId = user.value
  if (!active || !targetId || isSelf.value || active.signal.aborted || ratingSaving.value) return
  if (ratingDraftStars.value < 1 || ratingDraftStars.value > 5) {
    ratingFeedback.value = { tone: 'destructive', text: 'Bitte wähle 1 bis 5 Sterne.' }
    return
  }
  const comment = ratingDraftComment.value.trim()
  if (comment.length > 2000 || comment.includes('\0')) {
    ratingFeedback.value = {
      tone: 'destructive',
      text: 'Die Notiz darf höchstens 2.000 Zeichen ohne Nullzeichen enthalten.',
    }
    return
  }
  ratingSaving.value = true
  ratingFeedback.value = undefined
  try {
    const raw = await sessionRequest(
      active.client,
      active.session,
      'save_person_rating',
      { p_person_id: targetId, p_stars: ratingDraftStars.value, p_comment: comment || null },
      active.signal,
    )
    if (active.signal.aborted || user.value !== targetId) return
    const saved = savedRatingSchema.parse(raw)
    ratingData.value = saved
    ratingDraftStars.value = saved.stars
    ratingDraftComment.value = saved.comment
    ratingFeedback.value = { tone: 'success', text: 'Interne Bewertung gespeichert.' }
  } catch (cause) {
    if (active.signal.aborted || user.value !== targetId) return
    const status =
      typeof cause === 'object' && cause !== null && 'status' in cause ? Number(cause.status) : undefined
    const code = typeof cause === 'object' && cause !== null && 'code' in cause ? String(cause.code) : ''
    ratingFeedback.value = {
      tone: 'destructive',
      text:
        status === 401 || status === 403 || code === '42501'
          ? 'Keine Berechtigung zum Speichern dieser Bewertung.'
          : status === 400
            ? 'Bewertung ungültig. Bitte prüfe Sterne (1–5) und Notiz (max. 2.000 Zeichen).'
            : 'Bewertung konnte nicht gespeichert werden.',
    }
  } finally {
    if (!active.signal.aborted) ratingSaving.value = false
  }
}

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
    <PageHeader
      :title="loadedName || accountPerson?.display_name || 'Profil'"
      eyebrow="Personen"
      accent="mint"
      :level="2"
    >
      <template #actions>
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          :icon="copiedId ? 'i-lucide-check' : 'i-lucide-copy'"
          class="min-h-9 rounded-full"
          @click="copyId"
        >
          {{ copiedId ? 'ID kopiert' : 'ID kopieren' }}
        </UButton>
        <UButton
          v-if="canBrowsePeople"
          to="/people"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-arrow-left"
          class="min-h-9 rounded-full"
        >
          Zurück zu Personen
        </UButton>
        <UButton
          v-if="!isSelf"
          :to="{ path: '/chat', query: { contact: user } }"
          color="primary"
          variant="solid"
          size="sm"
          icon="i-lucide-message-square"
          class="min-h-9 rounded-full bg-linear-110 from-brand to-brand-deep text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
        >
          Nachricht senden
        </UButton>
        <UButton
          v-if="!manageItems.length && canEditProfile"
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-pencil"
          class="min-h-9 rounded-full"
          @click="profileDialogOpen = true"
        >
          Profil bearbeiten
        </UButton>
        <UButton
          v-if="!manageItems.length && canDeleteThisAccount"
          type="button"
          color="error"
          variant="solid"
          size="sm"
          icon="i-lucide-trash-2"
          class="min-h-9 rounded-full"
          @click="deleteDialogOpen = true"
        >
          Account löschen
        </UButton>
        <UDropdownMenu
          v-if="manageItems.length"
          :items="manageItems"
          :content="{ align: 'end', sideOffset: 6 }"
        >
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-more-horizontal"
            class="min-h-9 rounded-full"
            aria-label="Verwalten"
          >
            Verwalten
          </UButton>
        </UDropdownMenu>
      </template>
    </PageHeader>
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
    <div v-if="loadedDetails && !canShowAccountEvidence" class="grid min-w-0 gap-4 md:grid-cols-2">
      <UCard
        :class="portalCardClass({ accent: 'mint' })"
        :ui="{ body: 'grid min-w-0 content-start gap-3 p-5' }"
      >
        <h3 class="font-display font-semibold">Lebenslauf</h3>
        <div v-if="loadedDetails.cv" class="flex min-w-0 flex-wrap items-center justify-between gap-3">
          <div class="flex min-w-0 items-center gap-2">
            <UIcon
              name="i-lucide-file-text"
              class="size-4 shrink-0 text-muted-foreground"
              aria-hidden="true"
            />
            <span class="min-w-0 wrap-anywhere text-sm">{{ loadedDetails.cv.name }}</span>
          </div>
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-download"
            class="min-h-9 rounded-full"
            :disabled="!!downloading"
            @click="downloadProfileFile(loadedDetails.cv)"
          >
            Lebenslauf herunterladen
          </UButton>
        </div>
        <p v-else class="text-sm text-muted-foreground">Kein Lebenslauf hinterlegt.</p>
      </UCard>
      <UCard
        :class="portalCardClass({ accent: 'mint' })"
        :ui="{ body: 'grid min-w-0 content-start gap-3 p-5' }"
      >
        <h3 class="font-display font-semibold">Qualifikationsnachweise / Zertifikate</h3>
        <ul v-if="profileCertificates.length" class="divide-y divide-hairline">
          <li
            v-for="cert in profileCertificates"
            :key="cert.id"
            class="flex min-w-0 flex-wrap items-center justify-between gap-3 py-2 first:pt-0 last:pb-0"
          >
            <div class="flex min-w-0 items-center gap-2">
              <UIcon
                name="i-lucide-file-text"
                class="size-4 shrink-0 text-muted-foreground"
                aria-hidden="true"
              />
              <span class="min-w-0 wrap-anywhere text-sm">{{ cert.name }}</span>
            </div>
            <UButton
              color="neutral"
              variant="outline"
              size="sm"
              icon="i-lucide-download"
              class="min-h-9 rounded-full"
              :aria-label="cert.name + ' herunterladen'"
              :disabled="!!downloading"
              @click="downloadProfileFile(cert)"
            >
              Herunterladen
            </UButton>
          </li>
        </ul>
        <p v-else class="text-sm text-muted-foreground">Keine Zertifikate hinterlegt.</p>
      </UCard>
      <UAlert
        v-if="downloadError"
        color="error"
        variant="subtle"
        role="alert"
        description="Download fehlgeschlagen. Öffne das Profil erneut."
        class="md:col-span-2"
      />
    </div>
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
    <PortalDisclosure
      v-if="canShowRating"
      label="Interne Bewertung & Notiz"
      :open="ratingOpen"
      @update:open="onRatingToggle"
    >
      <template #icon>
        <UIcon name="i-lucide-star" class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
      </template>
      <div class="grid min-w-0 gap-4">
        <AsyncState v-if="ratingLoading" state="loading" />
        <AsyncState v-else-if="ratingError" :state="ratingError" @retry="loadPersonRating" />
        <template v-else-if="isSelf">
          <p v-if="!ratingData?.received?.length" class="text-sm text-muted-foreground">
            Noch keine Bewertungen erhalten.
          </p>
          <ul v-else class="divide-y divide-hairline">
            <li
              v-for="item in ratingData.received"
              :key="item.id"
              class="grid gap-1.5 py-3 first:pt-0 last:pb-0"
            >
              <div class="flex flex-wrap items-center gap-2">
                <UBadge color="warning" variant="subtle" class="tabular-nums">{{ item.stars }} / 5</UBadge>
                <div class="flex items-center gap-0.5" :aria-label="`${item.stars} von 5 Sternen`">
                  <UIcon
                    v-for="n in 5"
                    :key="n"
                    name="i-lucide-star"
                    class="size-3.5"
                    :class="n <= item.stars ? 'fill-current text-warning' : 'text-muted-foreground/40'"
                    aria-hidden="true"
                  />
                </div>
              </div>
              <p v-if="item.comment" class="text-sm wrap-anywhere">{{ item.comment }}</p>
              <p v-else class="text-xs text-muted-foreground">Keine Notiz hinterlegt.</p>
            </li>
          </ul>
        </template>
        <p v-else-if="ratingData === null" class="text-sm text-muted-foreground">
          Du bist für eine interne Bewertung dieses Profils nicht freigegeben.
        </p>
        <form v-else-if="ratingData" class="grid min-w-0 gap-4" @submit.prevent="savePersonRating">
          <div class="grid gap-2">
            <span class="block text-sm font-medium leading-none">Bewertung (1–5 Sterne)</span>
            <div class="flex flex-wrap items-center gap-1.5" role="group" aria-label="Sternebewertung">
              <UButton
                v-for="n in 5"
                :key="n"
                type="button"
                size="sm"
                square
                :color="ratingDraftStars === n ? 'primary' : 'neutral'"
                :variant="ratingDraftStars === n ? 'solid' : 'outline'"
                class="min-h-9 size-9 rounded-full"
                :aria-label="`${n} von 5 Sternen`"
                :aria-pressed="ratingDraftStars === n"
                :disabled="ratingSaving"
                @click="ratingDraftStars = n"
              >
                <UIcon
                  name="i-lucide-star"
                  class="size-4"
                  :class="n <= ratingDraftStars ? 'fill-current' : ''"
                  aria-hidden="true"
                />
              </UButton>
              <span v-if="ratingDraftStars" class="ms-2 text-sm text-muted-foreground tabular-nums">
                {{ ratingDraftStars }} / 5
              </span>
            </div>
          </div>
          <div class="grid gap-2">
            <div class="flex items-center justify-between gap-2">
              <label for="person-internal-rating-note" class="block text-sm font-medium leading-none">
                Interne Notiz
              </label>
              <span class="text-xs text-muted-foreground tabular-nums">
                {{ ratingDraftComment.length }} / 2000
              </span>
            </div>
            <UTextarea
              id="person-internal-rating-note"
              v-model="ratingDraftComment"
              :maxlength="2000"
              placeholder="Interne Beobachtungen oder Hinweise erfassen …"
              :disabled="ratingSaving"
              class="w-full"
            />
          </div>
          <UAlert
            v-if="ratingFeedback"
            :color="ratingFeedback.tone === 'destructive' ? 'error' : 'success'"
            variant="subtle"
            :role="ratingFeedback.tone === 'destructive' ? 'alert' : 'status'"
            :description="ratingFeedback.text"
          />
          <div class="flex flex-wrap gap-2">
            <UButton
              type="submit"
              color="primary"
              variant="solid"
              class="rounded-full"
              :disabled="
                ratingSaving ||
                ratingDraftStars < 1 ||
                ratingDraftStars > 5 ||
                ratingDraftComment.trim().length > 2000 ||
                !ratingChanged
              "
            >
              {{ ratingSaving ? 'Wird gespeichert …' : 'Bewertung speichern' }}
            </UButton>
          </div>
        </form>
      </div>
    </PortalDisclosure>
    <UModal
      v-if="accountPerson && profileDialogOpen"
      :open="profileDialogOpen"
      title="Kontoprofil bearbeiten"
      description="Profilangaben, Kontaktdaten, Kurzprofil, Sprachen und Zeitzone dieses Kontos anpassen."
      :dismissible="!profileBusy"
      :ui="{ content: 'w-[min(42rem,calc(100%-2rem))] sm:max-w-none' }"
      @update:open="onProfileDialogToggle"
    >
      <template #body>
        <PeopleManaged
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
