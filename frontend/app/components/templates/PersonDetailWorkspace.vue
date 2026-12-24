<script setup lang="ts">
import { useRoute, useRuntimeConfig, navigateTo } from '#app'
import { computed, defineAsyncComponent, onBeforeUnmount, ref, shallowRef, watch } from 'vue'
import {
  ArrowLeft,
  Check,
  Copy,
  Download,
  FileSignature,
  FileText,
  MessageSquare,
  MoreHorizontal,
  Pencil,
  Star,
  Trash2,
  UserCog,
} from 'lucide-vue-next'
import { z } from 'zod'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import PeopleEvidence from '~/components/templates/PeopleEvidence.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import DropdownMenu, { type MenuActionItem } from '~/components/ui/DropdownMenu.vue'
import Label from '~/components/ui/Label.vue'
import Textarea from '~/components/ui/Textarea.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { downloadDocument } from '~/lib/document-download'
import { deletionAccess } from '~/lib/entity-removal'
import { editProfileAllowed } from '~/lib/managed-account'
import { sessionRequest } from '~/lib/order-request'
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
const copiedId = ref(false)
let copiedIdTimer: ReturnType<typeof setTimeout> | undefined
onBeforeUnmount(() => clearTimeout(copiedIdTimer))
const copyIdValue = computed(() => accountPerson.value?.luminovia_user_id ?? user.value ?? '')
async function copyId() {
  if (!copyIdValue.value) return
  try {
    await navigator.clipboard.writeText(copyIdValue.value)
    copiedId.value = true
    clearTimeout(copiedIdTimer)
    copiedIdTimer = setTimeout(() => {
      copiedId.value = false
    }, 2000)
  } catch {
    copiedId.value = false
  }
}
const isSelf = computed(() => Boolean(user.value && user.value === session.value?.user.id))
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

const manageItems = computed<MenuActionItem[]>(() => {
  if (!permissions.value.includes('users.manage') || !user.value) return []
  const items: MenuActionItem[] = []
  if (canEditProfile.value) {
    items.push({ key: 'profile', label: 'Kontoprofil bearbeiten', icon: Pencil })
  }
  if (permissions.value.includes('contracts.manage')) {
    items.push({ key: 'contracts', label: 'Verträge verwalten', icon: FileSignature })
  }
  items.push({ key: 'account', label: 'Konto & Rollen verwalten', icon: UserCog })
  if (canDeleteThisAccount.value) {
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
    ratingOpen.value = false
    ratingLoaded.value = false
    ratingLoading.value = false
    ratingSaving.value = false
    ratingError.value = undefined
    ratingFeedback.value = undefined
    ratingData.value = undefined
    ratingDraftStars.value = 0
    ratingDraftComment.value = ''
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
        <Button type="button" variant="outline" size="sm" shape="pill" @click="copyId">
          <Check v-if="copiedId" class="size-4" aria-hidden="true" />
          <Copy v-else class="size-4" aria-hidden="true" />
          {{ copiedId ? 'ID kopiert' : 'ID kopieren' }}
        </Button>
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
        <Button
          v-if="canEditProfile"
          type="button"
          variant="outline"
          size="sm"
          shape="pill"
          @click="profileDialogOpen = true"
        >
          <Pencil class="size-4" aria-hidden="true" />
          Profil bearbeiten
        </Button>
        <Button
          v-if="canDeleteThisAccount"
          type="button"
          variant="destructive"
          size="sm"
          shape="pill"
          @click="deleteDialogOpen = true"
        >
          <Trash2 class="size-4" aria-hidden="true" />
          Account löschen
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
      <PeopleEvidence
        :ctx="ctx"
        :person="person"
        :reload-key="evidenceReloadKey"
        hide-heading
        hide-documents
        @loaded="onLoaded"
      />
    </Card>
    <div v-if="loadedDetails && !canShowAccountEvidence" class="grid min-w-0 gap-4 md:grid-cols-2">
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
    <Card
      v-if="canShowAccountEvidence && accountPerson"
      accent="mint"
      class="overflow-hidden rounded-2xl p-0"
    >
      <div class="border-b border-hairline px-5 py-4">
        <h3 class="font-display font-semibold">Dokumente &amp; Qualifikationsnachweise</h3>
      </div>
      <PeopleEvidence :ctx="ctx" :person="accountPerson" :reload-key="evidenceReloadKey" hide-heading />
    </Card>
    <Disclosure
      v-if="canShowRating"
      label="Interne Bewertung & Notiz"
      :open="ratingOpen"
      @update:open="onRatingToggle"
    >
      <template #icon>
        <Star class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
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
                <Badge variant="warning" class="tabular-nums">{{ item.stars }} / 5</Badge>
                <div class="flex items-center gap-0.5" :aria-label="`${item.stars} von 5 Sternen`">
                  <Star
                    v-for="n in 5"
                    :key="n"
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
            <Label>Bewertung (1–5 Sterne)</Label>
            <div class="flex flex-wrap items-center gap-1.5" role="group" aria-label="Sternebewertung">
              <Button
                v-for="n in 5"
                :key="n"
                type="button"
                size="icon-sm"
                shape="pill"
                :variant="ratingDraftStars === n ? 'default' : 'outline'"
                :aria-label="`${n} von 5 Sternen`"
                :aria-pressed="ratingDraftStars === n"
                :disabled="ratingSaving"
                @click="ratingDraftStars = n"
              >
                <Star
                  class="size-4"
                  :class="n <= ratingDraftStars ? 'fill-current' : ''"
                  aria-hidden="true"
                />
              </Button>
              <span v-if="ratingDraftStars" class="ms-2 text-sm text-muted-foreground tabular-nums">
                {{ ratingDraftStars }} / 5
              </span>
            </div>
          </div>
          <div class="grid gap-2">
            <div class="flex items-center justify-between gap-2">
              <Label for="person-internal-rating-note">Interne Notiz</Label>
              <span class="text-xs text-muted-foreground tabular-nums">
                {{ ratingDraftComment.length }} / 2000
              </span>
            </div>
            <Textarea
              id="person-internal-rating-note"
              v-model="ratingDraftComment"
              maxlength="2000"
              placeholder="Interne Beobachtungen oder Hinweise erfassen …"
              :disabled="ratingSaving"
            />
          </div>
          <Alert v-if="ratingFeedback" :tone="ratingFeedback.tone">{{ ratingFeedback.text }}</Alert>
          <div class="flex flex-wrap gap-2">
            <Button
              type="submit"
              shape="pill"
              :disabled="
                ratingSaving ||
                ratingDraftStars < 1 ||
                ratingDraftStars > 5 ||
                ratingDraftComment.trim().length > 2000 ||
                !ratingChanged
              "
            >
              {{ ratingSaving ? 'Wird gespeichert …' : 'Bewertung speichern' }}
            </Button>
          </div>
        </form>
      </div>
    </Disclosure>
    <Dialog
      v-if="accountPerson && profileDialogOpen"
      :open="profileDialogOpen"
      title="Kontoprofil bearbeiten"
      description="Profilangaben, Kontaktdaten, Kurzprofil, Sprachen und Zeitzone dieses Kontos anpassen."
      class="w-[min(42rem,calc(100%-2rem))]"
      @update:open="onProfileDialogToggle"
    >
      <PeopleManaged
        :ctx="ctx"
        :person="accountPerson"
        in-dialog
        @busy="profileBusy = $event"
        @saved="onProfileSaved"
        @cancel="profileDialogOpen = false"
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
