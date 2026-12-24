<script setup lang="ts">
import { computed, defineAsyncComponent, ref, shallowRef, watch, onScopeDispose } from 'vue'
import { useRoute, useRouter } from '#app'
import { onBeforeRouteLeave, onBeforeRouteUpdate } from 'vue-router'
import { z } from 'zod'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import type { Installation } from '~/lib/installation'
import { drafts, manageDraft, type CreatorContext, type Draft } from '~/lib/course-creator'
import { mayPlan } from '~/lib/course-planning'
import type { Options } from '~/lib/academy-courses'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseDraftList from '~/components/organisms/CourseDraftList.vue'
const CourseCreatorEditor = defineAsyncComponent(() => import('./CourseCreatorEditor.vue'))

const props = defineProps<{ flags: Installation; initialOptions?: Options }>()
const emit = defineEmits<{ created: [] }>()
const route = useRoute()
const router = useRouter()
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

const minute = (value: unknown) => (typeof value === 'string' ? value : null)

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
    entries.value = []
    if (!open.value) return
    if (
      route.query.creator === 'new' ||
      (route.query.startCreator === '1' && route.query.creator === undefined)
    ) {
      void router.replace({ query: { ...route.query, creator: crypto.randomUUID(), startCreator: '1' } })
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
    if (key.value) return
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
onScopeDispose(() => window.removeEventListener('beforeunload', beforeUnload))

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
      },
    })
    .then((failure) => {
      if (!failure) library.value = false
    })
}
function start() {
  navigate(crypto.randomUUID(), true)
}
function showCourse(run: string) {
  library.value = false
  void router.replace({
    path: props.flags.academy ? '/lms' : '/courses',
    query: { run, ...(!props.flags.academy && { view: 'course' }) },
  })
  emit('created')
}
async function manage(row: Draft, duplicate: boolean) {
  const request = ctx.value
  if (!request || busy.value) return
  busy.value = true
  error.value = ''
  if (duplicate && copy?.source !== row.id) copy = { id: crypto.randomUUID(), source: row.id }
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
</template>
