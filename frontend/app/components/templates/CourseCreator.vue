<script setup lang="ts">
import { computed, defineAsyncComponent, ref, shallowRef, watch, onScopeDispose } from 'vue'
import { useRoute, useRouter } from '#app'
import { useToast } from '#imports'
import { onBeforeRouteLeave, onBeforeRouteUpdate } from 'vue-router'
import { z } from 'zod'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import type { Installation } from '~/lib/installation'
import { drafts, manageDraft, type CreatorContext, type Draft } from '~/lib/course-creator'
import { mayPlan, planCompanies } from '~/lib/course-planning'
import { createScopedSessionRpc } from '~/lib/order-request'
import {
  createPlannerBlockHandlers,
  type PlannerBlockImporterHandlers,
  type PlannerBlockInsertPayload,
} from '~/lib/planner-blocks'
import { invalidateDomainQueries } from '~/lib/query-client'
import type { Options } from '~/lib/academy-courses'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseCreatorOfferPrompt from '~/components/organisms/CourseCreatorOfferPrompt.vue'
import CourseDraftList from '~/components/organisms/CourseDraftList.vue'
import { safeRandomUuid } from '~/lib/random-uuid'
const CourseCreatorEditor = defineAsyncComponent(() => import('./CourseCreatorEditor.vue'))
const JobCreateModal = defineAsyncComponent(() => import('./JobCreateModal.vue'))
const PlannerBlockImporterModal = defineAsyncComponent(
  () => import('~/components/organisms/PlannerBlockImporterModal.vue'),
)

const props = defineProps<{ flags: Installation; initialOptions?: Options }>()
const emit = defineEmits<{ created: [] }>()
const route = useRoute()
const router = useRouter()
const toast = useToast()
const client = usePortal()
const { session, permissions } = usePortalAuth()
const key = computed(() => z.uuid().safeParse(route.query.creator).data)
const library = ref(false)
const open = computed(
  () => library.value || route.query.creator !== undefined || route.query.startCreator === '1',
)
const entries = shallowRef<Draft[]>([])
const stage = ref<'ready' | 'loading' | 'unavailable' | 'denied'>('loading')
const error = ref('')
const busy = ref(false)
const saving = ref(false)
const dirty = ref(false)
const retry = ref(0)
const discard = ref('')
const ctx = shallowRef<CreatorContext>()
let copy: { id: string; source: string } | undefined
let blockAbort: AbortController | undefined
let companyAbort: AbortController | undefined

const canManageJobs = computed(() => !props.flags.academy && permissions.value.includes('jobs.manage'))
const canImportBlocks = computed(() => !props.flags.academy && mayPlan(permissions.value))
const createOfferAfterCourse = ref(route.query.next_action === 'offer')
const activeDraftNextAction = ref<'course' | 'offer' | null>(null)
const offerCourseRunId = ref('')
const offerModalOpen = ref(false)
const offerRecoveryOpen = ref(false)
const importerOpen = ref(false)
const importerCompanies = shallowRef<Array<{ id: string; name: string }>>([])
const lastImportedBlock = shallowRef<PlannerBlockInsertPayload | null>(null)

const blockHandlers = computed<PlannerBlockImporterHandlers | undefined>(() => {
  const actor = session.value
  if (!client || !actor || !canImportBlocks.value) return undefined
  return createPlannerBlockHandlers(() => {
    blockAbort?.abort()
    blockAbort = new AbortController()
    return createScopedSessionRpc(client, actor, blockAbort.signal)
  })
})
const minute = (value: unknown) => (typeof value === 'string' ? value : null)

watch(
  () => route.query.next_action,
  (nextAction) => {
    if (nextAction === 'offer' && canManageJobs.value) createOfferAfterCourse.value = true
  },
)

watch(
  [
    open,
    key,
    () => session.value?.user.id,
    () => permissions.value.join(','),
    () => props.flags.writable,
    retry,
  ],
  (_, __, cleanup) => {
    const control = new AbortController()
    cleanup(() => control.abort())
    ctx.value = undefined
    error.value = discard.value = ''
    busy.value = saving.value = dirty.value = false
    stage.value = 'loading'
    activeDraftNextAction.value = null
    if (!open.value) return
    if (
      route.query.creator === 'new' ||
      (route.query.startCreator === '1' && route.query.creator === undefined)
    ) {
      void router.replace({ query: { ...route.query, creator: safeRandomUuid(), startCreator: '1' } })
      return
    }
    if (
      !client ||
      !session.value ||
      !props.flags.writable ||
      (!props.flags.academy && !mayPlan(permissions.value)) ||
      (!key.value && route.query.creator !== undefined)
    ) {
      stage.value = 'denied'
      return
    }
    const request: CreatorContext = {
      client,
      session: session.value,
      permissions: permissions.value,
      signal: control.signal,
      flags: props.flags,
    }
    ctx.value = request
    if (key.value) {
      const known = entries.value.find((item) => item.id === key.value)
      if (known) activeDraftNextAction.value = known.next_action
      return
    }
    entries.value = []
    void drafts(request)
      .then((rows) => {
        if (control.signal.aborted) return
        entries.value = rows
        stage.value = 'ready'
      })
      .catch((reason) => {
        if (!control.signal.aborted)
          stage.value = reason.message === 'denied' || reason.code === '42501' ? 'denied' : 'unavailable'
      })
  },
  { immediate: true, flush: 'sync' },
)

function leaving() {
  return (
    !busy.value && !saving.value && (!dirty.value || window.confirm('Ungespeicherte Änderungen verwerfen?'))
  )
}
onBeforeRouteLeave(leaving)
onBeforeRouteUpdate((to, from) => to.query.creator === from.query.creator || leaving())
function beforeUnload(event: BeforeUnloadEvent) {
  if (!dirty.value && !busy.value && !saving.value) return
  event.preventDefault()
  event.returnValue = true
}
window.addEventListener('beforeunload', beforeUnload)
onScopeDispose(() => {
  window.removeEventListener('beforeunload', beforeUnload)
  blockAbort?.abort()
  companyAbort?.abort()
})

function navigate(id?: string, fresh = false) {
  if (busy.value || saving.value) return
  if (!key.value && !id && route.query.creator === undefined) {
    library.value = false
    return
  }
  void router
    .replace({
      query: {
        ...route.query,
        creator: id,
        startCreator: fresh ? '1' : undefined,
        planFrom: undefined,
        planUntil: undefined,
        planZone: undefined,
        next_action: undefined,
      },
    })
    .then((failure) => {
      if (!failure) library.value = false
    })
}
function start() {
  navigate(safeRandomUuid(), true)
}
function goToCourse(run: string) {
  library.value = false
  offerRecoveryOpen.value = false
  offerCourseRunId.value = ''
  void router.replace({
    path: props.flags.academy ? '/lms' : '/courses',
    query: { run, ...(!props.flags.academy && { view: 'course' }) },
  })
  emit('created')
}
function showCourse(run: string) {
  const matched = entries.value.find((item) => item.course_run_id === run)
  const shouldOffer =
    canManageJobs.value &&
    (createOfferAfterCourse.value ||
      activeDraftNextAction.value === 'offer' ||
      matched?.next_action === 'offer')
  if (!shouldOffer) return goToCourse(run)
  library.value = false
  offerCourseRunId.value = run
  offerRecoveryOpen.value = false
  offerModalOpen.value = true
  emit('created')
}
function onOfferModalUpdate(isOpen: boolean) {
  offerModalOpen.value = isOpen
  if (!isOpen && offerCourseRunId.value) offerRecoveryOpen.value = true
}
function onOfferCreated() {
  const run = offerCourseRunId.value
  toast.add({ title: 'Auftrag aus Kurs erstellt.', color: 'success' })
  invalidateDomainQueries('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
  offerModalOpen.value = offerRecoveryOpen.value = createOfferAfterCourse.value = false
  activeDraftNextAction.value = null
  if (run) goToCourse(run)
  else emit('created')
}
async function openBlockImporter() {
  importerOpen.value = true
  const actor = session.value
  if (!client || !actor || !canImportBlocks.value || importerCompanies.value.length) return
  companyAbort?.abort()
  const controller = new AbortController()
  companyAbort = controller
  try {
    const rows = await planCompanies({
      client,
      session: actor,
      permissions: permissions.value,
      signal: controller.signal,
    })
    if (!controller.signal.aborted)
      importerCompanies.value = rows.map((row) => ({ id: row.id, name: row.name }))
  } catch {
    // Importer still supports direct job_id lookup via training_block_review.
  }
}
function onBlockInserted(payload: PlannerBlockInsertPayload) {
  lastImportedBlock.value = payload
  toast.add({
    title: 'Trainingsbaustein übernommen.',
    description: `${payload.title || 'Baustein'} (${payload.slots.length} Termin(e)).`,
    color: 'success',
  })
}
async function manage(row: Draft, duplicate: boolean) {
  const request = ctx.value
  if (!request || busy.value) return
  busy.value = true
  error.value = ''
  if (duplicate && copy?.source !== row.id) copy = { id: safeRandomUuid(), source: row.id }
  try {
    const updated = await manageDraft(request, row, duplicate ? copy?.id : undefined)
    if (request.signal.aborted) return
    busy.value = false
    if (duplicate) {
      copy = undefined
      navigate(updated.id)
    } else retry.value++
  } catch {
    if (!request.signal.aborted) error.value = 'Änderung nicht bestätigt. Bitte gespeicherten Stand prüfen.'
  } finally {
    if (!request.signal.aborted) busy.value = false
  }
}
function reload() {
  if (leaving()) retry.value++
}
</script>
<template>
  <UButton color="neutral" variant="outline" class="rounded-full" @click="library = true"
    >Kursentwürfe</UButton
  >
  <UButton
    v-if="canImportBlocks"
    color="neutral"
    variant="ghost"
    icon="i-lucide-blocks"
    class="rounded-full"
    @click="void openBlockImporter()"
    >Bausteine</UButton
  >
  <UModal
    :open="open"
    :title="key ? 'Kurs erstellen' : 'Meine Kursentwürfe'"
    description="Persönliche Entwürfe und angelegte Kurse"
    :ui="{
      content: 'max-h-[90dvh] w-[min(64rem,calc(100%-2rem))] max-w-none',
      body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain p-5',
    }"
    @update:open="!$event && navigate()"
  >
    <template #body>
      <div
        v-if="canManageJobs && key"
        class="mb-4 flex flex-wrap items-center justify-between gap-2 rounded-xl border border-hairline bg-elevated px-3.5 py-2.5 text-xs"
      >
        <USwitch
          v-model="createOfferAfterCourse"
          label="Nach dem Anlegen direkt Auftrag (Angebot) erstellen"
        />
        <UBadge
          v-if="createOfferAfterCourse || activeDraftNextAction === 'offer'"
          color="info"
          variant="subtle"
          size="xs"
        >
          Nächster Schritt: Auftrag
        </UBadge>
      </div>
      <UAlert
        v-if="lastImportedBlock"
        color="info"
        variant="subtle"
        class="mb-4"
        :title="`Baustein bereit: ${lastImportedBlock.title || 'Importierter Baustein'}`"
        :description="`${lastImportedBlock.slots.length} Termin(e) abgerufen.`"
      />
      <AsyncState v-if="stage !== 'ready'" :state="stage" @retry="reload" />
      <CourseCreatorEditor
        v-if="key && ctx"
        v-model:busy="busy"
        v-model:saving="saving"
        v-model:dirty="dirty"
        v-model:error="error"
        v-model:stage="stage"
        :ctx="ctx"
        :draft-id="key"
        :fresh="route.query.startCreator === '1'"
        :flags="flags"
        :initial-options="initialOptions"
        :plan-from="minute(route.query.planFrom)"
        :plan-until="minute(route.query.planUntil)"
        :plan-zone="minute(route.query.planZone)"
        @open-course="showCourse"
      />
      <CourseDraftList
        v-else-if="stage === 'ready'"
        v-model:discard="discard"
        :entries="entries"
        :busy="busy"
        @start="start"
        @open-course="showCourse"
        @continue="navigate"
        @duplicate="manage($event, true)"
        @discard-confirm="manage($event, false)"
      />
      <UAlert
        v-if="error"
        color="error"
        variant="subtle"
        orientation="horizontal"
        role="alert"
        class="mt-4"
        :description="error"
      >
        <template #actions>
          <UButton color="neutral" variant="outline" size="sm" class="rounded-full" @click="reload"
            >Stand laden</UButton
          >
        </template>
      </UAlert>
    </template>
  </UModal>
  <JobCreateModal
    v-if="canManageJobs && offerModalOpen && offerCourseRunId"
    :open="offerModalOpen"
    :course-run-id="offerCourseRunId"
    @update:open="onOfferModalUpdate"
    @created="onOfferCreated"
  />
  <CourseCreatorOfferPrompt
    v-if="offerRecoveryOpen && offerCourseRunId"
    v-model:open="offerRecoveryOpen"
    @open-course="goToCourse(offerCourseRunId)"
    @create-offer="
      () => {
        offerRecoveryOpen = false
        offerModalOpen = true
      }
    "
  />
  <PlannerBlockImporterModal
    v-if="canImportBlocks && importerOpen"
    v-model:open="importerOpen"
    :companies="importerCompanies"
    :handlers="blockHandlers"
    :allow-template-insert="false"
    @insert="onBlockInserted"
  />
</template>
