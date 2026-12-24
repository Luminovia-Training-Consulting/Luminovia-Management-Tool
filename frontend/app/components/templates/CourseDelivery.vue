<script setup lang="ts">
import { featureAccent } from '~/lib/feature-accents'
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import CourseDeliveryFacts from '~/components/molecules/CourseDeliveryFacts.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseDeliveryForm from '~/components/organisms/CourseDeliveryForm.vue'
const CourseVenueForm = defineAsyncComponent(() => import('~/components/organisms/CourseVenueForm.vue'))
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { dateTimeRange } from '../../../shared/courses/dates'
import { courseFailure, type CourseDetail, type CourseFailure } from '~/lib/course-library'
import { mayPlan, type PlannerContext } from '~/lib/course-planning'
import { sessionRequest } from '~/lib/order-request'
import { invalidateDomainQueries } from '~/lib/query-client'
import {
  canEditDelivery,
  createVenue,
  deliveryRequest,
  isDeliveryAdminOverride,
  parseDelivery,
  readDelivery,
  readVenues,
  saveDelivery,
  deliveryDraft,
  deliveryError,
  venueDraft,
  type CourseVenue,
  type DeliveryDraft,
  type DeliveryView,
  type VenueDraft,
} from '~/lib/course-delivery'

const props = defineProps<{ course: CourseDetail }>()
const emit = defineEmits<{ reload: [] }>()
const client = usePortal()
const { session, permissions } = usePortalAuth()
const state = ref<CourseFailure | 'loading'>('loading')
const view = shallowRef<DeliveryView | null>()
const editable = computed(() => !props.course.archived_at && !!view.value && canEditDelivery(view.value))
const isOverride = computed(() => !!view.value && isDeliveryAdminOverride(view.value))
const venues = shallowRef<CourseVenue[]>([])
const venue = ref<VenueDraft>()
const draft = ref<DeliveryDraft>()
const busy = ref(false)
const locked = ref(false)
const failure = ref('')
const success = ref('')
const venueUnavailable = ref(false)
let ctx: PlannerContext | undefined
watch(
  [() => props.course.id, () => session.value?.user.id, () => permissions.value.join(',')],
  (_, __, cleanup) => {
    const controller = new AbortController()
    cleanup(() => controller.abort())
    const { signal } = controller
    view.value = draft.value = venue.value = undefined
    venues.value = []
    busy.value = locked.value = venueUnavailable.value = false
    failure.value = success.value = ''
    ctx = undefined
    if (!client || !session.value) {
      state.value = 'denied'
      return
    }
    state.value = 'loading'
    ctx = { client, session: session.value, permissions: permissions.value, signal }
    void readDelivery(ctx, props.course)
      .then((data) => {
        if (!signal.aborted) view.value = data
      })
      .catch((error) => {
        if (signal.aborted) return
        state.value = courseFailure(error)
        if (error instanceof Error && error.message === 'changed') failure.value = deliveryError(error)
      })
  },
  { immediate: true, flush: 'sync' },
)
function currentCtx(): PlannerContext | undefined {
  const active = session.value
  if (!ctx || !active || active.user.id !== ctx.session.user.id) return undefined
  return { ...ctx, session: active }
}
async function locations(scope: PlannerContext, current: DeliveryView) {
  if (!current.organisation_id || !mayPlan(scope.permissions)) return
  try {
    const rows = await readVenues(scope, current)
    if (!scope.signal.aborted) {
      venues.value = rows
      venueUnavailable.value = false
    }
  } catch {
    if (!scope.signal.aborted) venueUnavailable.value = true
  }
}
function openVenue() {
  if (!mayPlan(permissions.value)) {
    failure.value = 'Neue Veranstaltungsorte können derzeit nur durch die Verwaltung angelegt werden.'
    return
  }
  venue.value = venueDraft(props.course.time_zone)
}
async function edit() {
  const scope = currentCtx()
  const current = view.value
  if (!scope || !current || !editable.value || busy.value) return
  busy.value = true
  failure.value = success.value = ''
  try {
    await locations(scope, current)
    if (!scope.signal.aborted) draft.value = deliveryDraft(current)
  } catch (error) {
    if (!scope.signal.aborted) failure.value = deliveryError(error)
  } finally {
    if (!scope.signal.aborted) busy.value = false
  }
}
function cancel() {
  if (locked.value) {
    emit('reload')
    return
  }
  failure.value = success.value = ''
  if (venue.value) venue.value = undefined
  else draft.value = undefined
}
async function save() {
  const scope = currentCtx()
  const current = view.value
  if (!scope || !current || !draft.value || !editable.value || busy.value || locked.value) return
  busy.value = true
  failure.value = success.value = ''
  try {
    if (venue.value) {
      const id = await createVenue(scope, current, venue.value)
      scope.signal.throwIfAborted()
      venue.value = undefined
      await locations(scope, current)
      scope.signal.throwIfAborted()
      success.value = venues.value.some((row) => row.id === id)
        ? 'Ort gespeichert. Bitte wähle ihn für den Kurs oder Termin aus.'
        : 'Ort gespeichert. Bitte lade die Liste neu.'
      return
    }
    let saved: DeliveryView
    if (mayPlan(scope.permissions)) {
      saved = await saveDelivery(scope, props.course, current, draft.value)
    } else {
      const request = deliveryRequest(props.course, current, draft.value)
      const data = await sessionRequest(
        scope.client,
        scope.session,
        'save_training_delivery',
        request,
        scope.signal,
      )
      saved = parseDelivery(data, props.course)
      if (saved.revision !== current.revision + 1 || saved.organisation_id !== current.organisation_id)
        throw new Error('unconfirmed')
    }
    scope.signal.throwIfAborted()
    invalidateDomainQueries(`course-detail:${props.course.id}`, 'course-list:', 'agenda')
    view.value = saved
    draft.value = undefined
    success.value = 'Durchführung gespeichert.'
  } catch (error) {
    if (scope.signal.aborted) return
    const code = typeof error === 'object' && error && 'code' in error ? error.code : ''
    locked.value =
      code === 'PT409' ||
      code === '40001' ||
      (error instanceof Error && ['unconfirmed', 'changed'].includes(error.message)) ||
      (!!venue.value && !code && !(error instanceof Error && error.message === 'time_zone'))
    if (locked.value) venue.value = undefined
    failure.value = deliveryError(error)
  } finally {
    if (!scope.signal.aborted) busy.value = false
  }
}
</script>
<template>
  <div class="grid min-w-0 gap-4">
    <UAlert v-if="success" color="success" variant="subtle" role="status" :description="success" />
    <UAlert v-if="failure" color="error" variant="subtle" role="alert" :description="failure" />
    <UButton
      v-if="locked"
      color="neutral"
      variant="outline"
      class="justify-self-start"
      @click="emit('reload')"
      >Kurs neu laden</UButton
    >
    <AsyncState v-if="view === undefined" :state="state" @retry="emit('reload')" />
    <p v-else-if="!view" class="text-muted-foreground">
      Für diesen Kurs sind keine Zugangsdaten freigegeben.
    </p>
    <CourseVenueForm v-else-if="venue" v-model="venue" :busy="busy" @cancel="cancel" @save="save" />
    <template v-else-if="draft">
      <div v-if="isOverride" class="flex flex-wrap items-center gap-2">
        <UBadge color="warning" variant="subtle">Admin-Override aktiv</UBadge>
        <span class="text-xs text-muted-foreground">
          Änderung erfolgt außerhalb der regulären Sperre und wird protokolliert.
        </span>
      </div>
      <UAlert
        v-if="venueUnavailable"
        color="warning"
        variant="subtle"
        role="status"
        description="Das Ortsverzeichnis konnte nicht geladen werden. Bereits gewählte Orte bleiben gespeichert."
      />
      <CourseDeliveryForm
        v-model="draft"
        :view="view"
        :venues="venues"
        :busy="busy"
        :locked="locked"
        :zone="course.time_zone"
        @venue="openVenue"
        @save="save"
        @cancel="cancel"
      />
    </template>
    <template v-else>
      <div v-if="editable" class="flex flex-wrap items-center gap-2.5">
        <UButton :disabled="busy" class="whitespace-normal" @click="edit">{{
          busy ? 'Wird geladen …' : 'Ort und Meeting-Link einrichten'
        }}</UButton>
        <UBadge v-if="isOverride" color="warning" variant="subtle">Admin-Override aktiv</UBadge>
      </div>
      <p
        v-else-if="mayPlan(permissions) || (view.organisation_id && !course.archived_at)"
        class="text-muted-foreground"
      >
        Die Durchführung ist für Änderungen gesperrt. Bereits veröffentlichte Aufträge, Einschreibungen oder
        begonnene Termine können Änderungen verhindern.
      </p>
      <p v-if="!view.revision" class="text-muted-foreground">
        Noch keine gesonderten Angaben zur Durchführung.
      </p>
      <ol class="grid gap-3">
        <li
          v-for="(slot, index) in view.sessions.filter((row) => row.effective)"
          :key="slot.id"
          :class="[
            'space-y-2 rounded-xl border border-l-4 border-hairline/90 bg-surface-muted/30 px-4 py-3',
            featureAccent(index).rail,
          ]"
        >
          <h3 class="font-display font-bold tracking-tight tabular-nums">
            {{ dateTimeRange(slot.starts_at, slot.ends_at, 'de-DE', course.time_zone || 'UTC') }}
          </h3>
          <CourseDeliveryFacts v-if="slot.effective" :value="slot.effective" />
        </li>
      </ol>
    </template>
  </div>
</template>
