<script setup lang="ts">
import type { TabsItem } from '@nuxt/ui'
import { z } from 'zod'
import { computed, defineAsyncComponent, onMounted, onScopeDispose, ref, shallowRef, watch } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CompanyContacts from '~/components/molecules/CompanyContacts.vue'
const CourseVenueForm = defineAsyncComponent(() => import('~/components/organisms/CourseVenueForm.vue'))
const CompanyMembers = defineAsyncComponent(() => import('~/components/organisms/CompanyMembers.vue'))
const CompanyContracts = defineAsyncComponent(() => import('~/components/templates/CompanyContracts.vue'))
const CompanyDispatch = defineAsyncComponent(() => import('~/components/templates/CompanyDispatch.vue'))
const CompanyEdit = defineAsyncComponent(() => import('~/components/templates/CompanyEdit.vue'))
const CompanyIntegrations = defineAsyncComponent(
  () => import('~/components/templates/CompanyIntegrations.vue'),
)
const CompanyParticipants = defineAsyncComponent(
  () => import('~/components/templates/CompanyParticipants.vue'),
)
const CompanyRoster = defineAsyncComponent(() => import('~/components/templates/CompanyRoster.vue'))
import CompanyTransfer from '~/components/templates/CompanyTransfer.vue'
const CoursePresetEditor = defineAsyncComponent(() => import('~/components/templates/CoursePresetEditor.vue'))
const CustomerVisibility = defineAsyncComponent(() => import('~/components/templates/CustomerVisibility.vue'))
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)
const TakeoverExemption = defineAsyncComponent(() => import('~/components/templates/TakeoverExemption.vue'))
import {
  companyFailure,
  rosterAccess,
  unlinkCompanyMember,
  type Company,
  type CompanyContact,
  type CompanyContext,
  type CompanyEmployee,
  type CompanySetup,
} from '~/lib/company-directory'
import { companyPayload, freshFields } from '~/lib/company-edits'
import { deliveryError, locationLabel, venueDraft, type VenueDraft } from '~/lib/course-delivery'
import { presetVenues } from '~/lib/course-presets'
import { courseRpc } from '~/lib/course-request'
import { deletionAccess, type DeletableKind } from '~/lib/entity-removal'
import type { AccountStatusMeta } from '~/lib/people-directory'
import { invalidatePortalQueries } from '~/lib/query-client'
import { scopedRpc } from '~/lib/scoped-rpc'
import type { Venue } from '../../../shared/courses/delivery-schema'

const props = defineProps<{
  detail?: CompanyContext
  selected: Company
  edit: boolean
  contact?: CompanyContact | null
  permissions: readonly string[]
  actor: string
  canViewMembers: boolean
  canDeleteCompanies?: boolean
  contactsState: {
    rows: CompanyContact[]
    loading: boolean
    more: boolean
    failure?: 'unavailable' | 'denied'
  }
  membersState: {
    rows: CompanyEmployee[]
    loading: boolean
    more: boolean
    failure?: 'unavailable' | 'denied'
  }
  memberMeta?: Record<string, AccountStatusMeta>
  memberMetaLoading?: boolean
  dispatchTick?: number
  states: Record<string, CompanySetup>
  busy: string
  blocking?: boolean
  blockError?: string
}>()

const emit = defineEmits<{
  cancel: []
  saved: [id?: string, note?: string]
  'start-edit': []
  'toggle-block': []
  'refresh-contacts': []
  'load-contacts': []
  'edit-contact': [contact: CompanyContact | null]
  'load-members': [reset?: boolean]
  'member-unlinked': [memberId: string]
  'refresh-member-meta': []
  setup: [member: CompanyEmployee]
  'bulk-setup': [members: CompanyEmployee[]]
}>()

const confirmingBlock = ref(false)
const deletable = shallowRef<readonly string[]>([])
const canDeleteOrganisation = computed(() =>
  Boolean(props.canDeleteCompanies || deletable.value.includes('organisation')),
)
const removal = shallowRef<{ kind: DeletableKind; id: string; label: string }>()
const activeTab = ref('overview')
const membersRequested = ref(false)
const unlinkedIds = shallowRef<string[]>([])
const unlinkBusy = ref('')
const unlinkNotice = ref('')
const unlinkError = ref('')

const dispatchRef = ref<{
  setDefaultContact: (contactId: string) => Promise<void>
  refresh: () => Promise<void>
}>()
const defaultContactId = ref<string | null>(null)
const defaultContactSource = ref<'company_default' | 'company_single' | 'none' | null>(null)
const defaultContactReady = ref(false)
const defaultContactBusy = ref(false)
const contactBulkBusy = ref(false)
const contactBulkNotice = ref('')
const contactBulkError = ref('')
const contactDeleteQueue = shallowRef<CompanyContact[]>([])
const contactDeleteTotal = ref(0)
const contactDeleteDone = ref(0)
let advancingContactDelete = false
const activeContactDelete = computed(() => contactDeleteQueue.value[0])

async function bulkArchiveContacts(targets: CompanyContact[]) {
  const ctx = props.detail
  if (!ctx || contactBulkBusy.value || !targets.length) return
  contactBulkBusy.value = true
  contactBulkNotice.value = ''
  contactBulkError.value = ''
  let ok = 0
  let skipped = 0
  let failed = 0
  try {
    for (const target of targets) {
      if (ctx.signal.aborted) return
      if (target.archived_at) {
        skipped++
        continue
      }
      try {
        const snapshot = await freshFields(ctx, props.selected, target)
        if (snapshot.archived) {
          skipped++
          continue
        }
        const payload = companyPayload({ ...snapshot, archived: true }, true)
        const savedId = z.uuid().parse(
          await scopedRpc(ctx, 'save_organisation_contact', {
            p_id: target.id,
            p_organisation_id: props.selected.id,
            p_payload: payload,
          }),
        )
        if (savedId !== target.id) throw new Error('changed')
        ok++
      } catch {
        failed++
      }
    }
    if (ctx.signal.aborted) return
    if (ok) {
      emit('refresh-contacts')
      void dispatchRef.value?.refresh()
      contactBulkNotice.value = skipped
        ? `${ok} Kontakt(e) archiviert, ${skipped} übersprungen.`
        : `${ok} Kontakt(e) archiviert.`
    } else if (skipped && !failed) {
      contactBulkNotice.value = `${skipped} Kontakt(e) bereits archiviert.`
    }
    if (failed) {
      contactBulkError.value = `${failed} Kontakt(e) konnten nicht archiviert werden.`
    }
  } finally {
    if (!ctx.signal.aborted) contactBulkBusy.value = false
  }
}

function startBulkDeleteContacts(targets: CompanyContact[]) {
  if (!props.detail || !deletable.value.includes('organisation_contact') || !targets.length) return
  contactBulkNotice.value = ''
  contactBulkError.value = ''
  contactDeleteTotal.value = targets.length
  contactDeleteDone.value = 0
  advancingContactDelete = false
  contactDeleteQueue.value = [...targets]
}

function finishBulkDeleteContacts(finished: number) {
  contactDeleteQueue.value = []
  contactDeleteTotal.value = 0
  contactDeleteDone.value = 0
  if (!finished) return
  emit('refresh-contacts')
  void dispatchRef.value?.refresh()
  contactBulkNotice.value = `${finished} Kontakt(e) endgültig gelöscht.`
}

function onContactQueueDeleted() {
  if (!contactDeleteQueue.value[0]) return
  advancingContactDelete = true
  contactDeleteDone.value++
  const rest = contactDeleteQueue.value.slice(1)
  contactDeleteQueue.value = rest
  if (!rest.length) finishBulkDeleteContacts(contactDeleteDone.value)
}

function skipContactDeleteQueue() {
  if (!contactDeleteQueue.value.length) return
  advancingContactDelete = false
  const rest = contactDeleteQueue.value.slice(1)
  if (!rest.length) finishBulkDeleteContacts(contactDeleteDone.value)
  else contactDeleteQueue.value = rest
}

function onContactQueueOpen(open: boolean) {
  if (open) return
  if (advancingContactDelete) {
    advancingContactDelete = false
    return
  }
  finishBulkDeleteContacts(contactDeleteDone.value)
}

watch(
  () => props.dispatchTick,
  () => {
    void dispatchRef.value?.refresh()
  },
)

const venues = shallowRef<Venue[]>([])
const venuesLoaded = ref(false)
const venuesLoading = ref(false)
const venuesError = ref<'unavailable' | 'denied'>()
const venueForm = ref<VenueDraft>()
const editingVenue = shallowRef<Venue>()
const venueBusy = ref(false)
const venueNotice = ref('')
const venueFormError = ref('')
let venueController: AbortController | undefined

const canRoster = computed(() => Boolean(props.detail && !props.selected.archived_at))
const canVenues = computed(() =>
  Boolean(props.detail && !props.selected.archived_at && props.permissions.includes('courses.manage')),
)
const canContracts = computed(() => Boolean(props.detail && props.permissions.includes('contracts.manage')))
const canParticipants = computed(() =>
  Boolean(props.detail && !props.selected.archived_at && props.permissions.includes('courses.manage')),
)
const canIntegrations = computed(() =>
  Boolean(props.detail && !props.selected.archived_at && props.permissions.includes('organisations.manage')),
)
const canUnlinkMembers = computed(() =>
  Boolean(props.detail && !props.selected.archived_at && rosterAccess(props.permissions)),
)
const visibleMembersState = computed(() => ({
  ...props.membersState,
  rows: props.membersState.rows.filter((row) => !unlinkedIds.value.includes(row.id)),
}))

const tabItems = computed<TabsItem[]>(() => [
  { value: 'overview', slot: 'overview', label: 'Übersicht & Kontakte' },
  ...(props.canViewMembers ? [{ value: 'members', slot: 'members', label: 'Mitarbeitende' }] : []),
  ...(canRoster.value ? [{ value: 'roster', slot: 'roster', label: 'Lehrkräfte & Sperren' }] : []),
  ...(canVenues.value ? [{ value: 'venues', slot: 'venues', label: 'Standorte' }] : []),
  ...(canContracts.value ? [{ value: 'contracts', slot: 'contracts', label: 'Verträge' }] : []),
  ...(canParticipants.value ? [{ value: 'participants', slot: 'participants', label: 'Teilnehmende' }] : []),
  ...(canIntegrations.value
    ? [{ value: 'integrations', slot: 'integrations', label: 'Integrationen & Webhooks' }]
    : []),
])

onMounted(async () => {
  const ctx = props.detail
  if (!ctx) return
  try {
    const access = await deletionAccess(ctx)
    if (!ctx.signal.aborted) deletable.value = access.kinds
  } catch {
    deletable.value = []
  }
})
onScopeDispose(() => {
  venueController?.abort()
  contactDeleteQueue.value = []
})

function resetDefaultContact() {
  defaultContactId.value = null
  defaultContactSource.value = null
  defaultContactReady.value = false
  defaultContactBusy.value = false
}

function onDefaultContact(payload: {
  contactId: string | null
  source: 'company_default' | 'company_single' | 'none' | null
  ready: boolean
}) {
  defaultContactId.value = payload.contactId
  defaultContactSource.value = payload.source
  defaultContactReady.value = payload.ready
}

async function setDefaultContact(contact: CompanyContact) {
  if (!dispatchRef.value || defaultContactBusy.value) return
  defaultContactBusy.value = true
  try {
    await dispatchRef.value.setDefaultContact(contact.id)
  } finally {
    if (!props.detail?.signal.aborted) defaultContactBusy.value = false
  }
}

function removed() {
  const done = removal.value
  removal.value = undefined
  if (done?.kind === 'organisation') {
    invalidatePortalQueries('companies:')
    emit('saved')
  } else if (done?.kind === 'account') emit('load-members', true)
  else {
    emit('refresh-contacts')
    void dispatchRef.value?.refresh()
  }
}

async function unlinkMember(member: CompanyEmployee) {
  const ctx = props.detail
  if (!ctx || unlinkBusy.value || !canUnlinkMembers.value) return
  unlinkBusy.value = member.id
  unlinkNotice.value = ''
  unlinkError.value = ''
  try {
    await unlinkCompanyMember(ctx, props.selected.id, member.id)
    if (ctx.signal.aborted) return
    unlinkedIds.value = [...unlinkedIds.value, member.id]
    emit('member-unlinked', member.id)
    unlinkNotice.value = `Zuordnung für ${member.display_name || 'Firmenkonto'} aufgehoben.`
  } catch (error) {
    if (!ctx.signal.aborted) {
      unlinkError.value =
        companyFailure(error) === 'denied'
          ? 'Keine Berechtigung zum Aufheben dieser Zuordnung.'
          : 'Zuordnung konnte nicht aufgehoben werden. Bitte prüfe den aktuellen Stand.'
    }
  } finally {
    if (!ctx.signal.aborted) unlinkBusy.value = ''
  }
}

async function bulkUnlinkMembers(targets: CompanyEmployee[]) {
  const ctx = props.detail
  if (!ctx || unlinkBusy.value || !canUnlinkMembers.value || !targets.length) return
  unlinkBusy.value = 'bulk'
  unlinkNotice.value = ''
  unlinkError.value = ''
  let ok = 0
  let failed = 0
  try {
    for (const member of targets) {
      if (ctx.signal.aborted) return
      try {
        await unlinkCompanyMember(ctx, props.selected.id, member.id)
        unlinkedIds.value = [...unlinkedIds.value, member.id]
        emit('member-unlinked', member.id)
        ok++
      } catch {
        failed++
      }
    }
    if (ok) unlinkNotice.value = `${ok} Zuordnung(en) aufgehoben.`
    if (failed) unlinkError.value = `${failed} Zuordnung(en) konnten nicht aufgehoben werden.`
  } finally {
    if (!ctx.signal.aborted) unlinkBusy.value = ''
  }
}

function bulkSetupMembers(targets: CompanyEmployee[]) {
  emit('bulk-setup', targets)
}

async function loadVenues() {
  const ctx = props.detail
  if (!ctx || !canVenues.value) return
  venueController?.abort()
  venueController = new AbortController()
  const signal = AbortSignal.any([venueController.signal, ctx.signal])
  venuesLoading.value = true
  venuesError.value = undefined
  try {
    const rows = await presetVenues({ client: ctx.client, session: ctx.session, signal }, props.selected.id)
    if (signal.aborted) return
    venues.value = rows
    venuesLoaded.value = true
  } catch (error) {
    if (!signal.aborted) venuesError.value = companyFailure(error)
  } finally {
    if (!signal.aborted) venuesLoading.value = false
  }
}

function venueDetailsMap(source: Record<string, unknown>): Record<string, string> {
  const clean: Record<string, string> = {}
  for (const [key, value] of Object.entries(source)) {
    if (typeof value === 'string') clean[key] = value
  }
  return clean
}

function startVenue(venue?: Venue) {
  editingVenue.value = venue
  venueNotice.value = ''
  venueFormError.value = ''
  const base = venueDraft(props.selected.time_zone)
  venueForm.value = venue
    ? {
        name: venue.details.name ?? '',
        street: venue.details.street ?? '',
        house_number: venue.details.house_number ?? '',
        postal_code: venue.details.postal_code ?? '',
        city: venue.details.city ?? '',
        country: venue.details.country ?? '',
        room: venue.details.room ?? '',
        time_zone: venue.details.time_zone ?? base.time_zone,
      }
    : base
}

function cancelVenue() {
  venueForm.value = undefined
  editingVenue.value = undefined
  venueFormError.value = ''
}

async function persistVenue(
  current: Venue | undefined,
  details: Record<string, string>,
  options: { isDefault: boolean; archived: boolean; successMessage: string; closeForm?: boolean },
) {
  const ctx = props.detail
  if (!ctx || venueBusy.value) return
  venueController?.abort()
  venueController = new AbortController()
  const signal = AbortSignal.any([venueController.signal, ctx.signal])
  venueBusy.value = true
  venueNotice.value = ''
  venueFormError.value = ''
  try {
    await courseRpc({ client: ctx.client, session: ctx.session, signal }, 'save_training_venue', {
      p_organisation_id: props.selected.id,
      p_venue_id: current?.id ?? null,
      p_expected_revision: current?.revision ?? 0,
      p_payload: {
        details,
        is_default: options.archived ? false : options.isDefault,
        archived: options.archived,
      },
    })
    invalidatePortalQueries('venues:')
    if (signal.aborted) return
    if (options.closeForm) cancelVenue()
    venueNotice.value = options.successMessage
    await loadVenues()
  } catch (error) {
    if (!signal.aborted) venueFormError.value = deliveryError(error)
  } finally {
    if (!signal.aborted) venueBusy.value = false
  }
}

async function saveVenue() {
  const draft = venueForm.value
  if (!props.detail || !draft || venueBusy.value) return
  const name = draft.name.trim()
  const city = draft.city.trim()
  const country = draft.country.trim()
  const zone = draft.time_zone.trim()
  if (!name || !city || !country || !zone) {
    venueFormError.value = 'Bitte Bezeichnung, Ort, Land und Zeitzone angeben.'
    return
  }
  try {
    new Intl.DateTimeFormat('de', { timeZone: zone })
  } catch {
    venueFormError.value = 'Bitte eine gültige Zeitzone eingeben, zum Beispiel Europe/Berlin.'
    return
  }
  const current = editingVenue.value
  const cleanDetails = venueDetailsMap({
    ...(current?.details ?? {}),
    ...draft,
    name,
    city,
    country,
    time_zone: zone,
  })
  const archived = Boolean(current?.archived_at)
  await persistVenue(current, cleanDetails, {
    isDefault: archived ? false : (current?.is_default ?? false),
    archived,
    successMessage: current ? 'Standort aktualisiert.' : 'Standort gespeichert.',
    closeForm: true,
  })
}

async function setDefaultVenue(venue: Venue) {
  if (venue.archived_at || venue.is_default) return
  await persistVenue(venue, venueDetailsMap(venue.details), {
    isDefault: true,
    archived: false,
    successMessage: 'Standard-Standort aktualisiert.',
  })
}

async function toggleVenueArchive(venue: Venue) {
  const archiving = !venue.archived_at
  await persistVenue(venue, venueDetailsMap(venue.details), {
    isDefault: false,
    archived: archiving,
    successMessage: archiving ? 'Standort archiviert.' : 'Standort wiederhergestellt.',
  })
}

watch(activeTab, (tab) => {
  if (tab === 'venues' && !venuesLoaded.value && !venuesLoading.value) void loadVenues()
  if (
    tab === 'members' &&
    props.canViewMembers &&
    !membersRequested.value &&
    !props.membersState.rows.length &&
    !props.membersState.loading &&
    !props.membersState.failure
  ) {
    membersRequested.value = true
    emit('load-members')
  }
})

watch([() => props.edit, () => props.contact !== undefined], ([editing, editingContact]) => {
  if (editing || editingContact) resetDefaultContact()
})

watch(
  () => props.selected.id,
  () => {
    venueController?.abort()
    activeTab.value = 'overview'
    membersRequested.value = false
    unlinkedIds.value = []
    unlinkBusy.value = ''
    unlinkNotice.value = ''
    unlinkError.value = ''
    contactBulkBusy.value = false
    contactBulkNotice.value = ''
    contactBulkError.value = ''
    contactDeleteQueue.value = []
    contactDeleteTotal.value = 0
    contactDeleteDone.value = 0
    resetDefaultContact()
    venues.value = []
    venuesLoaded.value = false
    venuesLoading.value = false
    venuesError.value = undefined
    venueForm.value = undefined
    editingVenue.value = undefined
    venueNotice.value = ''
    venueFormError.value = ''
  },
)

watch([() => props.selected.id, () => props.selected.archived_at], () => {
  confirmingBlock.value = false
})

function confirmBlock() {
  confirmingBlock.value = false
  emit('toggle-block')
}
</script>

<template>
  <CompanyEdit
    v-if="detail && (edit || contact !== undefined)"
    :ctx="detail"
    :company="selected"
    :person="contact"
    @cancel="$emit('cancel')"
    @saved="(id, note) => $emit('saved', id, note)"
  />
  <template v-else>
    <div class="grid gap-2">
      <div class="flex flex-wrap items-center gap-2">
        <UButton color="neutral" variant="outline" :disabled="blocking" @click="$emit('start-edit')"
          >Unternehmen bearbeiten</UButton
        >
        <template v-if="!confirmingBlock">
          <UButton
            v-if="selected.archived_at"
            color="neutral"
            variant="outline"
            icon="i-lucide-circle-check"
            :disabled="blocking"
            @click="confirmingBlock = true"
          >
            Unternehmen entsperren
          </UButton>
          <UButton
            v-else
            color="neutral"
            variant="outline"
            icon="i-lucide-ban"
            class="border-danger/40 text-danger hover:bg-danger/10 hover:text-danger"
            :disabled="blocking"
            @click="confirmingBlock = true"
          >
            Unternehmen sperren
          </UButton>
          <UButton
            v-if="detail && canDeleteOrganisation"
            color="error"
            variant="solid"
            icon="i-lucide-trash-2"
            :disabled="blocking"
            @click="removal = { kind: 'organisation', id: selected.id, label: selected.name }"
          >
            Endgültig löschen
          </UButton>
        </template>
      </div>
      <div
        v-if="confirmingBlock"
        class="flex flex-wrap items-center gap-2 rounded-lg border border-hairline bg-canvas p-3 text-sm"
      >
        <p class="w-full wrap-anywhere">
          {{
            selected.archived_at
              ? `${selected.name} wieder freigeben?`
              : `${selected.name} sperren? Gesperrte Unternehmen bleiben im Verzeichnis sichtbar.`
          }}
        </p>
        <UButton
          size="sm"
          :color="selected.archived_at ? 'primary' : 'error'"
          variant="solid"
          :disabled="blocking"
          @click="confirmBlock"
        >
          {{ selected.archived_at ? 'Entsperrung bestätigen' : 'Sperrung bestätigen' }}
        </UButton>
        <UButton
          size="sm"
          color="neutral"
          variant="outline"
          :disabled="blocking"
          @click="confirmingBlock = false"
        >
          Abbrechen
        </UButton>
      </div>
      <UAlert v-if="blockError" color="error" variant="subtle" role="alert" :description="blockError" />
    </div>

    <UTabs
      :model-value="activeTab"
      :items="tabItems"
      aria-label="Unternehmensbereiche"
      :ui="{
        root: 'grid min-w-0 gap-3',
        list: 'inline-flex max-w-full flex-wrap items-center gap-1 rounded-2xl border border-hairline bg-surface-muted/80 p-1.5',
        indicator: 'hidden',
        trigger:
          'min-h-10 cursor-pointer rounded-xl px-4 py-1.5 text-sm font-semibold text-muted-foreground transition-colors duration-150 hover:bg-card/60 hover:text-foreground data-[state=active]:bg-primary data-[state=active]:text-primary-foreground data-[state=active]:shadow-sm',
        content: 'grid min-w-0 gap-4 pt-2',
      }"
      @update:model-value="activeTab = String($event)"
    >
      <template #overview>
        <p v-if="selected.industry || selected.time_zone" class="text-sm text-muted-foreground wrap-anywhere">
          {{ [selected.industry, selected.time_zone].filter(Boolean).join(' · ') }}
        </p>
        <TakeoverExemption
          v-if="detail && permissions.includes('organisations.manage')"
          :key="'takeover-' + selected.id"
          :ctx="detail"
          kind="organisation"
          :id="selected.id"
          silent-denied
        />
        <PortalDisclosure
          v-if="
            !selected.archived_at &&
            (detail ||
              canViewMembers ||
              (permissions.includes('jobs.manage') && permissions.includes('organisations.manage')))
          "
          label="Weitere Unternehmensaktionen"
          trigger-class="text-xs text-muted-foreground"
          content-class="grid gap-3 pt-2"
        >
          <CompanyTransfer
            v-if="detail"
            :key="'transfer-' + selected.id"
            :ctx="detail"
            :company="selected"
            :contacts="contactsState.rows"
            @changed="$emit('refresh-contacts')"
          />
          <UButton
            v-if="canViewMembers"
            color="neutral"
            variant="outline"
            size="sm"
            :to="'/admin/accounts?company=' + selected.id"
          >
            Firmenkonto einladen
          </UButton>
          <CustomerVisibility
            v-if="
              detail && permissions.includes('jobs.manage') && permissions.includes('organisations.manage')
            "
            :key="'visibility-' + selected.id"
            :ctx="detail"
            :company="selected.id"
          />
        </PortalDisclosure>
        <CoursePresetEditor
          v-if="detail && !selected.archived_at && permissions.includes('courses.manage')"
          :key="'presets-' + selected.id"
          :company="selected.id"
          :contacts="contactsState.rows"
        />
        <CompanyDispatch
          v-if="detail && !selected.archived_at"
          ref="dispatchRef"
          :key="'dispatch-' + selected.id"
          :ctx="detail"
          :company="selected"
          auto-load
          @changed="$emit('refresh-contacts')"
          @default-contact="onDefaultContact"
        />
        <UAlert
          v-if="contactBulkNotice"
          color="success"
          variant="subtle"
          role="status"
          :description="contactBulkNotice"
        />
        <UAlert
          v-if="contactBulkError"
          color="error"
          variant="subtle"
          role="alert"
          :description="contactBulkError"
        />
        <UAlert
          v-if="activeContactDelete && contactDeleteTotal > 1"
          color="info"
          variant="subtle"
          role="status"
          :description="`Löschfortschritt: ${contactDeleteDone} / ${contactDeleteTotal} Kontakte abgeschlossen.`"
        />
        <CompanyContacts
          v-bind="contactsState"
          :can-delete="deletable.includes('organisation_contact')"
          :can-archive="
            Boolean(detail && !selected.archived_at && permissions.includes('organisations.manage'))
          "
          :default-contact-id="defaultContactId"
          :default-contact-source="defaultContactSource"
          :can-set-default="Boolean(detail && !selected.archived_at && defaultContactReady)"
          :default-busy="defaultContactBusy || contactBulkBusy"
          @load="$emit('load-contacts')"
          @edit="$emit('edit-contact', $event)"
          @set-default="setDefaultContact"
          @bulk-archive="bulkArchiveContacts"
          @bulk-delete="startBulkDeleteContacts"
          @remove="
            removal = { kind: 'organisation_contact', id: $event.id, label: $event.name || 'Ohne Namen' }
          "
        />
        <section
          v-if="detail && canDeleteOrganisation"
          class="grid gap-2 rounded-lg border border-danger/30 p-3"
          aria-label="Gefahrenbereich"
        >
          <h3 class="font-semibold text-danger">Gefahrenbereich</h3>
          <p class="text-sm text-muted-foreground">
            Das Unternehmen und abhängige Daten werden nach Prüfung endgültig entfernt.
          </p>
          <UButton
            color="error"
            variant="solid"
            size="sm"
            class="justify-self-start"
            @click="removal = { kind: 'organisation', id: selected.id, label: selected.name }"
          >
            Unternehmen endgültig löschen
          </UButton>
        </section>
      </template>

      <template #members>
        <UAlert
          v-if="unlinkNotice"
          color="success"
          variant="subtle"
          role="status"
          :description="unlinkNotice"
        />
        <UAlert v-if="unlinkError" color="error" variant="subtle" role="alert" :description="unlinkError" />
        <CompanyMembers
          v-if="canViewMembers"
          v-bind="visibleMembersState"
          :actor="actor"
          :company="selected"
          :states="states"
          :member-meta="memberMeta"
          :member-meta-loading="memberMetaLoading"
          :busy="busy || unlinkBusy"
          :can-delete="deletable.includes('account')"
          :can-unlink="canUnlinkMembers"
          @setup="$emit('setup', $event)"
          @bulk-setup="bulkSetupMembers"
          @unlink="unlinkMember"
          @bulk-unlink="bulkUnlinkMembers"
          @remove="removal = { kind: 'account', id: $event.id, label: $event.display_name || 'Firmenkonto' }"
          @load="$emit('load-members')"
          @refresh-meta="$emit('refresh-member-meta')"
        />
      </template>

      <template #roster>
        <CompanyRoster
          v-if="detail && !selected.archived_at"
          :key="'roster-' + selected.id"
          :ctx="detail"
          :company="selected"
        />
      </template>

      <template #venues>
        <section class="grid min-w-0 gap-3 text-sm" aria-label="Standorte">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <h3 class="font-semibold">Standorte</h3>
            <UButton
              v-if="!venueForm"
              size="sm"
              color="neutral"
              variant="outline"
              icon="i-lucide-plus"
              :disabled="venueBusy"
              @click="startVenue()"
            >
              Neuer Standort
            </UButton>
          </div>
          <UAlert
            v-if="venueNotice"
            color="success"
            variant="subtle"
            role="status"
            :description="venueNotice"
          />
          <UAlert
            v-if="venueFormError"
            color="error"
            variant="subtle"
            role="alert"
            :description="venueFormError"
          />
          <CourseVenueForm
            v-if="venueForm"
            v-model="venueForm"
            :busy="venueBusy"
            :editing="Boolean(editingVenue)"
            @save="saveVenue"
            @cancel="cancelVenue"
          />
          <template v-else>
            <AsyncState v-if="venuesLoading" state="loading" />
            <AsyncState v-else-if="venuesError" :state="venuesError" @retry="loadVenues" />
            <AsyncState
              v-else-if="!venues.length"
              state="empty"
              message="Noch keine Standorte für dieses Unternehmen hinterlegt."
            />
            <ul v-else class="divide-y divide-hairline">
              <li v-for="venue in venues" :key="venue.id" class="grid gap-2 py-3 wrap-anywhere">
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <div class="flex min-w-0 flex-wrap items-center gap-2">
                    <UIcon
                      name="i-lucide-map-pin"
                      class="size-4 shrink-0 text-muted-foreground"
                      aria-hidden="true"
                    />
                    <strong class="font-medium">{{ locationLabel(venue.details) || 'Standort' }}</strong>
                    <UBadge v-if="venue.is_default && !venue.archived_at" color="neutral" variant="subtle"
                      >Standard</UBadge
                    >
                    <UBadge v-if="venue.archived_at" color="neutral" variant="outline">Archiviert</UBadge>
                  </div>
                  <div class="flex flex-wrap items-center gap-1">
                    <UButton
                      v-if="!venue.archived_at && !venue.is_default"
                      size="sm"
                      color="neutral"
                      variant="outline"
                      :disabled="venueBusy"
                      @click="setDefaultVenue(venue)"
                    >
                      Als Standard-Standort
                    </UButton>
                    <UButton
                      size="sm"
                      color="neutral"
                      variant="ghost"
                      :disabled="venueBusy"
                      @click="startVenue(venue)"
                    >
                      Bearbeiten
                    </UButton>
                    <UButton
                      v-if="!venue.archived_at"
                      size="sm"
                      color="neutral"
                      variant="ghost"
                      class="text-danger"
                      :disabled="venueBusy"
                      @click="toggleVenueArchive(venue)"
                    >
                      Archivieren
                    </UButton>
                    <UButton
                      v-else
                      size="sm"
                      color="neutral"
                      variant="outline"
                      :disabled="venueBusy"
                      @click="toggleVenueArchive(venue)"
                    >
                      Wiederherstellen
                    </UButton>
                  </div>
                </div>
                <p
                  v-if="venue.details.street || venue.details.postal_code || venue.details.city"
                  class="text-xs text-muted-foreground"
                >
                  {{
                    [
                      [venue.details.street, venue.details.house_number].filter(Boolean).join(' '),
                      [venue.details.postal_code, venue.details.city].filter(Boolean).join(' '),
                      venue.details.country,
                    ]
                      .filter(Boolean)
                      .join(', ')
                  }}
                </p>
              </li>
            </ul>
          </template>
        </section>
      </template>

      <template #contracts>
        <CompanyContracts
          v-if="detail && permissions.includes('contracts.manage')"
          :key="'contract-' + selected.id"
          :ctx="detail"
          :company="selected"
          management
          auto-open
        />
      </template>

      <template #participants>
        <CompanyParticipants
          v-if="detail && !selected.archived_at && permissions.includes('courses.manage')"
          :key="selected.id"
          :ctx="detail"
          :company="selected"
          auto-load
          embedded
        />
      </template>

      <template #integrations>
        <CompanyIntegrations
          v-if="detail && !selected.archived_at && permissions.includes('organisations.manage')"
          :key="'integrations-' + selected.id"
          :ctx="detail"
          :company="selected"
        />
      </template>
    </UTabs>

    <PermanentDeletionDialog
      v-if="detail && removal"
      :open="!!removal"
      :ctx="detail"
      :kind="removal.kind"
      :target-id="removal.id"
      :target-label="removal.label"
      @update:open="
        (value) => {
          if (!value) removal = undefined
        }
      "
      @deleted="removed"
    />

    <PermanentDeletionDialog
      v-if="detail && activeContactDelete"
      :key="activeContactDelete.id"
      :open="true"
      :ctx="detail"
      kind="organisation_contact"
      :target-id="activeContactDelete.id"
      :target-label="
        contactDeleteTotal > 1
          ? `${contactDeleteDone + 1} / ${contactDeleteTotal}: ${activeContactDelete.name || 'Ohne Namen'}`
          : activeContactDelete.name || 'Ohne Namen'
      "
      :can-skip="contactDeleteQueue.length > 0"
      @update:open="onContactQueueOpen"
      @skip="skipContactDeleteQueue"
      @deleted="onContactQueueDeleted"
    />
  </template>
</template>
