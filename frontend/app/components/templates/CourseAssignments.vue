<script setup lang="ts">
import { useRoute, useRouter } from '#app'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import {
  isRevisionConflict,
  readAssignments,
  writeAssignment,
  type Change,
  type Projection,
} from '~/lib/course-assignments'
import type { CourseWorkspace, WorkspaceContext } from '~/lib/course-workspace'
import CourseAssignmentEditor from '~/components/organisms/CourseAssignmentEditor.vue'
import AssignmentSelectorBar from '~/components/molecules/AssignmentSelectorBar.vue'
import AssignmentStatusHeader from '~/components/molecules/AssignmentStatusHeader.vue'
import CourseAssignmentDetail from '~/components/templates/CourseAssignmentDetail.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'

const props = withDefaults(
  defineProps<{
    ctx: WorkspaceContext
    room: CourseWorkspace
    zone: string
    disabled?: boolean
    eager?: boolean
  }>(),
  { eager: true },
)

const opened = ref(props.eager)
watch(
  () => props.eager,
  (next) => {
    if (next) opened.value = true
  },
)

const route = useRoute()
const router = useRouter()

const linkedAssignment = computed(() => {
  const raw = typeof route.query.assignment === 'string' ? route.query.assignment : ''
  const parsed = z.uuid().safeParse(raw)
  return parsed.success ? parsed.data.toLowerCase() : ''
})

const selected = ref(linkedAssignment.value)
const creating = ref(false)
const offset = ref(0)
const reloadTick = ref(0)
const resetEpoch = ref(0)
const loading = ref(false)
const parentBusy = ref(false)
const detailBusy = ref(false)
const loadError = ref('')
const actionError = ref('')
const notice = ref('')
const editorConflict = ref(false)
const projection = shallowRef<Projection>()

const busy = computed(() => parentBusy.value || detailBusy.value)
const resetKey = computed(() => `${selected.value}:${resetEpoch.value}`)

let activeLoad: AbortController | undefined
const actionController = new AbortController()
onScopeDispose(() => {
  activeLoad?.abort()
  actionController.abort()
})

const isPlanningOnly = computed(
  () => !props.room.academy && props.room.access.client && !props.room.access.staff && !props.room.access.learner,
)
const canManage = computed(() => Boolean(projection.value?.can_manage && props.room.writable))
const detail = computed(() => (creating.value ? undefined : projection.value?.detail ?? undefined))
const effectiveZone = computed(() => props.zone || props.room.zone || 'Europe/Berlin')

function scopedContext(signal: AbortSignal): WorkspaceContext {
  return {
    ...props.ctx,
    signal: AbortSignal.any([props.ctx.signal, signal]),
  }
}

function syncQuery(next: string) {
  const current = typeof route.query.assignment === 'string' ? route.query.assignment.toLowerCase() : ''
  if (current === next) return
  void router.replace({
    query: {
      ...route.query,
      assignment: next || undefined,
    },
  })
}

watch(linkedAssignment, (next) => {
  if (next !== selected.value) {
    selected.value = next
    creating.value = false
    offset.value = 0
    editorConflict.value = false
    resetEpoch.value++
  }
})

watch(
  [opened, () => props.room.id, () => props.ctx.session.access_token, selected, creating, offset, reloadTick],
  ([isOpen]) => {
    if (!isOpen) return
    activeLoad?.abort()
    const controller = new AbortController()
    activeLoad = controller
    loading.value = true
    loadError.value = ''
    const requestedKey = creating.value ? '' : selected.value
    const requestedOffset = creating.value ? 0 : offset.value
    void readAssignments(scopedContext(controller.signal), props.room, requestedKey, requestedOffset)
      .then((data) => {
        if (!controller.signal.aborted) {
          projection.value = data
          editorConflict.value = false
        }
      })
      .catch((err) => {
        if (controller.signal.aborted) return
        const code = err instanceof Error ? err.message : ''
        loadError.value =
          code === 'denied'
            ? 'Kein Zugriff auf diese Aufgabe.'
            : 'Kursaufgaben konnten nicht geladen werden.'
      })
      .finally(() => {
        if (!controller.signal.aborted) loading.value = false
      })
  },
  { immediate: true },
)

function chooseAssignment(value: string | undefined = '') {
  const next = value.trim().toLowerCase()
  creating.value = false
  offset.value = 0
  selected.value = next
  actionError.value = ''
  notice.value = ''
  editorConflict.value = false
  resetEpoch.value++
  syncQuery(next)
}

function startCreate() {
  creating.value = true
  offset.value = 0
  selected.value = ''
  actionError.value = ''
  notice.value = ''
  editorConflict.value = false
  resetEpoch.value++
  syncQuery('')
}

function refresh() {
  actionError.value = ''
  editorConflict.value = false
  reloadTick.value++
}

function describeActionError(err: unknown) {
  if (isRevisionConflict(err)) {
    editorConflict.value = true
    return 'Der Stand hat sich geändert (PT409). Bitte lade die Aufgabe neu und prüfe deine Eingaben.'
  }
  const code = typeof err === 'object' && err && 'code' in err ? err.code : undefined
  const message = err instanceof Error ? err.message : ''
  if (code === '42501' || message === 'denied') return 'Diese Aktion ist derzeit nicht erlaubt.'
  if (message === 'locked') return 'Die Gruppenmitglieder sind nach der ersten Abgabe gesperrt.'
  if (message === 'deadline') return 'Die neue Frist muss nach dem aktuellen Termin liegen.'
  if (message === 'review') return 'Bitte alle Bewertungsstufen und bei Überarbeitung ein Feedback angeben.'
  if (message === 'team') return 'Bitte Teammitglieder und Bewertungsraster prüfen.'
  if (message === 'import') return 'Die Importdaten entsprechen nicht den aktuellen Abgaben.'
  return 'Aktion nicht bestätigt. Bitte prüfe die Eingaben und lade den Stand neu.'
}

const changeNotices: Partial<Record<Change['action'], string>> = {
  save: 'Entwurf gespeichert.',
  publish: 'Aufgabe veröffentlicht.',
  extend: 'Fristverlängerung gespeichert.',
  save_team: 'Gruppe gespeichert.',
  remove_team: 'Gruppe entfernt.',
  review: 'Bewertung gespeichert.',
  submit: 'Abgabe eingereicht.',
}

async function handleChange(change: Change) {
  const view = projection.value
  if (!view || busy.value || props.disabled) return
  parentBusy.value = true
  actionError.value = ''
  notice.value = ''
  editorConflict.value = false
  try {
    const savedId = await writeAssignment(scopedContext(actionController.signal), props.room, view, change)
    if (actionController.signal.aborted) return
    if (change.action === 'save' && creating.value) {
      creating.value = false
      selected.value = savedId.toLowerCase()
      offset.value = 0
      syncQuery(savedId.toLowerCase())
      notice.value = 'Aufgabe als Entwurf gespeichert.'
    } else {
      notice.value = changeNotices[change.action] ?? ''
    }
    reloadTick.value++
  } catch (err) {
    if (!actionController.signal.aborted) actionError.value = describeActionError(err)
  } finally {
    if (!actionController.signal.aborted) parentBusy.value = false
  }
}
</script>
<template>
  <Card
    v-if="!opened"
    id="course-assignments"
    class="flex flex-wrap items-center justify-between gap-3 p-4 text-sm"
  >
    <h3 class="text-base font-semibold">Kursaufgaben</h3>
    <Button variant="outline" @click="opened = true">Aufgaben öffnen</Button>
  </Card>
  <Card v-else id="course-assignments" class="grid min-w-0 gap-4 p-4 text-sm">
    <AssignmentStatusHeader
      :writable="room.writable"
      :is-planning-only="isPlanningOnly"
      :notice="notice"
      :action-error="actionError"
      :loading="loading"
      :busy="busy"
      :load-error="loadError"
      :selected="selected"
      @refresh="refresh"
      @show-all="chooseAssignment('')"
    />

    <template v-if="projection">
      <AssignmentSelectorBar
        :assignments="projection.assignments"
        :selected="selected"
        :creating="creating"
        :can-manage="canManage"
        :disabled="busy || !!disabled"
        @choose="chooseAssignment"
        @create="startCreate"
      />

      <CourseAssignmentEditor
        v-if="canManage && creating"
        :zone="effectiveZone"
        :disabled="busy || !!disabled"
        :conflict="editorConflict"
        @change="handleChange"
        @cancel="creating = false"
        @reload="refresh"
      />

      <CourseAssignmentDetail
        v-else-if="detail"
        :ctx="ctx"
        :room="room"
        :projection="projection"
        :detail="detail"
        :zone="effectiveZone"
        :offset="offset"
        :busy="busy"
        :loading="loading"
        :disabled="disabled"
        :editor-conflict="editorConflict"
        :reset-key="resetKey"
        :describe-error="describeActionError"
        @change="handleChange"
        @cancel="chooseAssignment('')"
        @reload="reloadTick++"
        @update:offset="offset = $event"
        @update:busy="detailBusy = $event"
        @notice="notice = $event"
        @error="actionError = $event"
      />
    </template>
  </Card>
</template>
