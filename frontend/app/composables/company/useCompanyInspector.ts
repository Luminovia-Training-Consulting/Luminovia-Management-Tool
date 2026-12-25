import type { TabsItem } from '@nuxt/ui'
import { computed, onMounted, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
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
import { deliveryError, venueDraft, type VenueDraft } from '~/lib/course-delivery'
import { presetVenues } from '~/lib/course-presets'
import { courseRpc } from '~/lib/course-request'
import { deletionAccess, type DeletableKind } from '~/lib/entity-removal'
import type { AccountStatusMeta } from '~/lib/people-directory'
import { invalidatePortalQueries } from '~/lib/query-client'
import { scopedRpc } from '~/lib/scoped-rpc'
import type { Venue } from '../../../shared/courses/delivery-schema'
import { abortSignalAny } from '~/lib/abort-signal'

export interface CompanyInspectorProps {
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
}

export interface CompanyInspectorCallbacks {
  onSaved: (id?: string, note?: string) => void
  onToggleBlock: () => void
  onRefreshContacts: () => void
  onLoadMembers: (reset?: boolean) => void
  onMemberUnlinked: (memberId: string) => void
  onBulkSetup: (members: CompanyEmployee[]) => void
}

export function useCompanyInspector(props: CompanyInspectorProps, callbacks: CompanyInspectorCallbacks) {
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
        callbacks.onRefreshContacts()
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
    callbacks.onRefreshContacts()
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
    Boolean(
      props.detail && !props.selected.archived_at && props.permissions.includes('organisations.manage'),
    ),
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
    ...(canParticipants.value
      ? [{ value: 'participants', slot: 'participants', label: 'Teilnehmende' }]
      : []),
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
      callbacks.onSaved()
    } else if (done?.kind === 'account') callbacks.onLoadMembers(true)
    else {
      callbacks.onRefreshContacts()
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
      callbacks.onMemberUnlinked(member.id)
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
          callbacks.onMemberUnlinked(member.id)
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
    callbacks.onBulkSetup(targets)
  }

  async function loadVenues() {
    const ctx = props.detail
    if (!ctx || !canVenues.value) return
    venueController?.abort()
    venueController = new AbortController()
    const signal = abortSignalAny([venueController.signal, ctx.signal])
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
    const signal = abortSignalAny([venueController.signal, ctx.signal])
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
      callbacks.onLoadMembers()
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
    callbacks.onToggleBlock()
  }

  return {
    confirmingBlock,
    deletable,
    canDeleteOrganisation,
    removal,
    activeTab,
    unlinkBusy,
    unlinkNotice,
    unlinkError,
    dispatchRef,
    defaultContactId,
    defaultContactSource,
    defaultContactReady,
    defaultContactBusy,
    contactBulkBusy,
    contactBulkNotice,
    contactBulkError,
    contactDeleteQueue,
    contactDeleteTotal,
    contactDeleteDone,
    activeContactDelete,
    bulkArchiveContacts,
    startBulkDeleteContacts,
    onContactQueueDeleted,
    skipContactDeleteQueue,
    onContactQueueOpen,
    venues,
    venuesLoading,
    venuesError,
    venueForm,
    editingVenue,
    venueBusy,
    venueNotice,
    venueFormError,
    canUnlinkMembers,
    visibleMembersState,
    tabItems,
    onDefaultContact,
    setDefaultContact,
    removed,
    unlinkMember,
    bulkUnlinkMembers,
    bulkSetupMembers,
    loadVenues,
    startVenue,
    cancelVenue,
    saveVenue,
    setDefaultVenue,
    toggleVenueArchive,
    confirmBlock,
  }
}
