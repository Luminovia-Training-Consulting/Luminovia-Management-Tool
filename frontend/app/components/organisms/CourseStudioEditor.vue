<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, onScopeDispose, ref, shallowRef, toRaw, watch } from 'vue'
import { dateTime, validZone } from '../../../shared/courses/dates'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import CourseStudioBlocksEditor from '~/components/organisms/CourseStudioBlocksEditor.vue'
import CourseStudioToolbar from '~/components/organisms/CourseStudioToolbar.vue'
import { useDirtyGuard } from '~/composables/useDirtyGuard'
import {
  actions,
  mayEdit,
  reviewLabels,
  scheduledInstant,
  lessonText,
  paragraphs,
  curriculum,
  type Curriculum,
  type Lesson,
  type Studio,
  type StudioChange,
} from '~/lib/course-studio'
import {
  applyMarkdownFormat,
  editableRichLesson,
  markdownToRichDoc,
  richDocToMarkdown,
  type FormatAction,
} from '~/lib/course-studio-rich'
import type { CourseWorkspace } from '~/lib/course-workspace'
import { safeRandomUuid } from '~/lib/random-uuid'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'

const CourseStudioPreview = defineAsyncComponent(() => import('./CourseStudioPreview.vue'))
const reviewKinds = ['request_review', 'approve_review', 'return_review', 'cancel_review', 'publish'] as const

const props = defineProps<{ room: CourseWorkspace; data: Studio }>()
const emit = defineEmits<{ change: [action: StudioChange] }>()
function cloneCurriculum(value: Curriculum): Curriculum {
  return JSON.parse(JSON.stringify(value)) as Curriculum
}

const initial = shallowRef<Curriculum>(props.data.draft_content ?? props.data.published_content)
const draft = ref<Curriculum>(cloneCurriculum(initial.value))
const moduleIndex = ref('0')
const lessonIndex = ref('0')
const date = ref('')
const selected = ref('')
const pending = shallowRef<StudioChange>()
const bodyWrapRef = ref<HTMLElement | null>(null)
const dirty = ref(false)
const valid = ref(curriculum.safeParse(draft.value).success)
const validationPending = ref(false)
const bodyText = ref('')
const previewOpen = ref(false)

let bodyPendingParse = false
let bodyTimer: ReturnType<typeof setTimeout> | undefined
let validationTimer: ReturnType<typeof setTimeout> | undefined
let suppressDirtyWatchRef: Curriculum | undefined
let skipNextValidationWatch = false
let prevRoomId = props.room.id
let prevDraftVersion = props.data.draft_version
let prevPublishedVersion = props.data.published_version

useDirtyGuard(dirty)

const explicitZone = computed(() => (props.room.zone && validZone(props.room.zone) ? props.room.zone : null))
const courseTimeZone = computed(() => explicitZone.value ?? Intl.DateTimeFormat().resolvedOptions().timeZone)

const active = computed(() => draft.value.modules[Number(moduleIndex.value)])
const lesson = computed(() => active.value?.lessons[Number(lessonIndex.value)])
const canEditBody = computed(() => Boolean(lesson.value && editableRichLesson(lesson.value.body)))

function clearTimers() {
  if (bodyTimer) clearTimeout(bodyTimer)
  if (validationTimer) clearTimeout(validationTimer)
  bodyTimer = validationTimer = undefined
}

function syncBodyText() {
  if (!lesson.value) {
    bodyText.value = ''
    return
  }
  bodyText.value = canEditBody.value ? richDocToMarkdown(lesson.value.body) : lessonText(lesson.value.body)
}

function flushBodyParse() {
  if (bodyTimer) {
    clearTimeout(bodyTimer)
    bodyTimer = undefined
  }
  if (!bodyPendingParse) return
  bodyPendingParse = false
  if (lesson.value && canEditBody.value) {
    lesson.value.body = markdownToRichDoc(bodyText.value)
  }
}

function refreshValidationNow() {
  if (validationTimer) {
    clearTimeout(validationTimer)
    validationTimer = undefined
  }
  validationPending.value = false
  valid.value = curriculum.safeParse(draft.value).success
  dirty.value = JSON.stringify(initial.value) !== JSON.stringify(draft.value)
}

function flushPendingEdits() {
  flushBodyParse()
  refreshValidationNow()
}

function scheduleValidation() {
  validationPending.value = true
  if (validationTimer) clearTimeout(validationTimer)
  validationTimer = setTimeout(() => {
    validationTimer = undefined
    flushBodyParse()
    refreshValidationNow()
  }, 250)
}

syncBodyText()
onScopeDispose(clearTimers)

watch(
  () =>
    [
      props.room.id,
      props.data.draft_version,
      props.data.published_version,
      props.data.review?.state ?? null,
      props.data.review?.publish_at ?? null,
    ] as const,
  ([roomId, draftVersion, publishedVersion]) => {
    const roomChanged = roomId !== prevRoomId
    const versionChanged = draftVersion !== prevDraftVersion || publishedVersion !== prevPublishedVersion
    prevRoomId = roomId
    prevDraftVersion = draftVersion
    prevPublishedVersion = publishedVersion

    pending.value = undefined
    if (!roomChanged && !versionChanged) {
      date.value = ''
      if (!dirty.value && !bodyPendingParse) {
        const nextInitial = props.data.draft_content ?? props.data.published_content
        initial.value = nextInitial
        const cloned = cloneCurriculum(nextInitial)
        suppressDirtyWatchRef = cloned
        draft.value = cloned
        syncBodyText()
        valid.value = curriculum.safeParse(cloned).success
      }
      return
    }

    const prevModId = roomChanged ? undefined : active.value?.id
    const prevLessonId = roomChanged ? undefined : lesson.value?.id
    clearTimers()
    bodyPendingParse = false
    validationPending.value = false
    const nextInitial = props.data.draft_content ?? props.data.published_content
    initial.value = nextInitial
    const cloned = cloneCurriculum(nextInitial)
    suppressDirtyWatchRef = cloned
    draft.value = cloned
    dirty.value = false
    if (roomChanged) {
      moduleIndex.value = '0'
      lessonIndex.value = '0'
    } else {
      const modIdx = prevModId ? cloned.modules.findIndex((m) => m.id === prevModId) : -1
      const resolvedModIdx =
        modIdx >= 0
          ? modIdx
          : Math.min(Number(moduleIndex.value) || 0, Math.max(0, cloned.modules.length - 1))
      moduleIndex.value = String(resolvedModIdx)
      const mod = cloned.modules[resolvedModIdx]
      const lesIdx = mod && prevLessonId ? mod.lessons.findIndex((l) => l.id === prevLessonId) : -1
      const resolvedLesIdx = mod
        ? lesIdx >= 0
          ? lesIdx
          : Math.min(Number(lessonIndex.value) || 0, Math.max(0, mod.lessons.length - 1))
        : 0
      lessonIndex.value = String(resolvedLesIdx)
    }
    date.value = ''
    selected.value = ''
    syncBodyText()
    valid.value = curriculum.safeParse(cloned).success
  },
)

watch(
  draft,
  () => {
    if (toRaw(draft.value) === suppressDirtyWatchRef) {
      suppressDirtyWatchRef = undefined
      return
    }
    if (skipNextValidationWatch) {
      skipNextValidationWatch = false
      return
    }
    dirty.value = true
    scheduleValidation()
  },
  { deep: true },
)

const moduleItems = computed<PortalSelectItem[]>(() =>
  draft.value.modules.map((row, i) =>
    selectItem(`${row.title}${row.archived ? ' · Archiv' : ''}`, String(i)),
  ),
)
const lessonItems = computed<PortalSelectItem[]>(() =>
  (active.value?.lessons ?? []).map((row, i) =>
    selectItem(`${row.title}${row.archived ? ' · Archiv' : ''}`, String(i)),
  ),
)
const versionItems = computed<PortalSelectItem[]>(() => [
  selectItem('Bitte wählen', ''),
  ...props.data.versions.map((version) =>
    selectItem(`Version ${version.version} · ${version.module_count} Module`, String(version.version)),
  ),
])
const duration = computed({
  get: () => String(lesson.value?.duration_minutes ?? 0),
  set: (value) => {
    if (lesson.value) lesson.value.duration_minutes = value === '' ? 0 : Number(value)
  },
})

function onBodyInput(value: string) {
  bodyText.value = value
  if (!lesson.value || !canEditBody.value) return
  dirty.value = true
  bodyPendingParse = true
  validationPending.value = true
  if (bodyTimer) clearTimeout(bodyTimer)
  bodyTimer = setTimeout(() => {
    bodyTimer = undefined
    flushBodyParse()
    refreshValidationNow()
  }, 250)
}

const allowed = (kind: StudioChange['kind']) => mayEdit(props.room, props.data, kind)
const scheduled = computed(() => {
  try {
    return !!scheduledInstant(date.value, explicitZone.value ?? undefined)
  } catch {
    return false
  }
})
function selectModule(index: string) {
  if (index === moduleIndex.value) return
  flushBodyParse()
  moduleIndex.value = index
  lessonIndex.value = '0'
  syncBodyText()
}
function selectLesson(index: string) {
  if (index === lessonIndex.value) return
  flushBodyParse()
  lessonIndex.value = index
  syncBodyText()
}
function addModule() {
  flushBodyParse()
  moduleIndex.value = String(draft.value.modules.length)
  lessonIndex.value = '0'
  draft.value.modules.push({ id: safeRandomUuid(), title: 'Neues Modul', description: '', lessons: [] })
  syncBodyText()
  dirty.value = true
  scheduleValidation()
}
function addLesson() {
  if (!active.value) return
  flushBodyParse()
  lessonIndex.value = String(active.value.lessons.length)
  active.value.lessons.push({
    id: safeRandomUuid(),
    title: 'Neue Lektion',
    duration_minutes: 0,
    objectives: '',
    body: paragraphs(''),
  })
  syncBodyText()
  dirty.value = true
  scheduleValidation()
}
function saveDraft() {
  flushPendingEdits()
  if (!dirty.value || !valid.value) return
  emit('change', { kind: 'save_draft', content: draft.value })
}
function setBlocks(next?: Lesson['blocks']) {
  if (!lesson.value) return
  if (next) lesson.value.blocks = next
  else delete lesson.value.blocks
}
function setMaterials(next?: Lesson['material_ids']) {
  if (!lesson.value) return
  if (next) lesson.value.material_ids = next
  else delete lesson.value.material_ids
}
async function formatBody(action: FormatAction, href?: string) {
  if (!lesson.value || !canEditBody.value) return
  const el = bodyWrapRef.value?.querySelector('textarea') ?? null
  const current = bodyText.value
  const start = el?.selectionStart ?? current.length
  const end = el?.selectionEnd ?? current.length
  const next = applyMarkdownFormat(current, start, end, action, href)
  bodyText.value = next.text
  bodyPendingParse = false
  if (bodyTimer) {
    clearTimeout(bodyTimer)
    bodyTimer = undefined
  }
  skipNextValidationWatch = true
  lesson.value.body = markdownToRichDoc(next.text)
  refreshValidationNow()
  await nextTick()
  const updatedEl = bodyWrapRef.value?.querySelector('textarea') ?? null
  if (updatedEl) {
    updatedEl.focus()
    updatedEl.setSelectionRange(next.start, next.end)
  }
}
</script>
<template>
  <div class="grid min-w-0 gap-3">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <p>Entwurf {{ data.draft_version }} · Veröffentlichung {{ data.published_version }}</p>
      <UButton v-if="lesson" size="xs" variant="soft" icon="i-lucide-eye" @click="previewOpen = true">
        Vorschau
      </UButton>
    </div>
    <p v-if="data.review">
      {{ reviewLabels[data.review.state] }}
      <template v-if="data.review.publish_at">
        {{ dateTime(data.review.publish_at, 'de', courseTimeZone) }} ({{ courseTimeZone }})
      </template>
    </p>
    <div v-if="pending" class="grid gap-2" role="group" aria-label="Änderung bestätigen">
      <p>
        {{ actions[pending.kind] }}?
        <span v-if="pending.kind === 'restore'">
          Version {{ pending.source }} ersetzt den aktuellen Entwurf.
        </span>
        <span v-if="pending.kind === 'schedule_publish'">{{ pending.date }} ({{ courseTimeZone }})</span>
      </p>
      <UButton type="button" @click="emit('change', pending)">Verbindlich bestätigen</UButton>
      <UButton type="button" color="neutral" variant="outline" @click="pending = undefined"
        >Abbrechen</UButton
      >
    </div>
    <template v-else>
      <fieldset class="grid min-w-0 gap-2" :disabled="!allowed('save_draft')">
        <label v-if="draft.modules.length">
          Modul
          <USelect
            :model-value="moduleIndex"
            :items="moduleItems"
            value-key="value"
            label-key="label"
            class="w-full"
            @update:model-value="selectModule(fromSelectValue($event) || '0')"
          />
        </label>
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          :disabled="draft.modules.length >= 40"
          @click="addModule"
        >
          Modul ergänzen
        </UButton>
        <template v-if="active">
          <label>Modultitel<UInput v-model="active.title" maxlength="150" class="w-full" /></label>
          <label
            >Beschreibung<UTextarea v-model="active.description" maxlength="1000" class="w-full"
          /></label>
          <UCheckbox
            :model-value="Boolean(active.archived)"
            label="Modul archivieren"
            @update:model-value="active.archived = $event === true"
          />
          <label v-if="active.lessons.length">
            Lektion
            <USelect
              :model-value="lessonIndex"
              :items="lessonItems"
              value-key="value"
              label-key="label"
              class="w-full"
              @update:model-value="selectLesson(fromSelectValue($event) || '0')"
            />
          </label>
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            :disabled="active.lessons.length >= 100"
            @click="addLesson"
          >
            Lektion ergänzen
          </UButton>
          <template v-if="lesson">
            <label>Lektionstitel<UInput v-model="lesson.title" maxlength="150" class="w-full" /></label>
            <label>
              Minuten
              <UInput
                :model-value="duration"
                type="number"
                min="0"
                max="1440"
                class="w-full"
                @update:model-value="duration = String($event ?? '')"
              />
            </label>
            <label>Lernziele<UTextarea v-model="lesson.objectives" maxlength="1000" class="w-full" /></label>
            <div v-if="canEditBody" ref="bodyWrapRef" class="grid min-w-0 gap-1.5">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <span class="text-sm font-medium">Inhalt</span>
                <CourseStudioToolbar :disabled="!allowed('save_draft')" @format="formatBody" />
              </div>
              <UTextarea
                :model-value="bodyText"
                :rows="8"
                maxlength="20000"
                class="w-full"
                @update:model-value="onBodyInput(String($event ?? ''))"
              />
              <p class="text-xs text-muted">
                Markdown-Formatierung (**fett**, *kursiv*, ## Überschrift, - Liste, `Code`, [Text](URL)).
              </p>
            </div>
            <div v-else>
              <p class="text-muted">Formatierter Inhalt bleibt unverändert.</p>
              <p class="whitespace-pre-wrap">{{ bodyText }}</p>
            </div>
            <CourseStudioBlocksEditor
              :lesson-id="lesson.id"
              :blocks="lesson.blocks"
              :material-ids="lesson.material_ids"
              :resources="room.resources"
              :disabled="!allowed('save_draft')"
              @update:blocks="setBlocks"
              @update:material-ids="setMaterials"
            />
            <UCheckbox
              :model-value="Boolean(lesson.archived)"
              label="Lektion archivieren"
              @update:model-value="lesson.archived = $event === true"
            />
          </template>
        </template>
      </fieldset>
      <template v-if="dirty">
        <p v-if="!valid && !validationPending" class="text-danger" role="alert">
          Titel, Dauer und Größe des Entwurfs prüfen.
        </p>
        <UButton type="button" :disabled="!valid && !validationPending" @click="saveDraft">
          Entwurf speichern
        </UButton>
      </template>
      <template v-else>
        <div class="flex flex-wrap gap-2">
          <template v-for="kind in reviewKinds" :key="kind">
            <UButton
              v-if="allowed(kind)"
              type="button"
              color="neutral"
              variant="outline"
              @click="pending = { kind }"
            >
              {{ actions[kind] }}
            </UButton>
          </template>
        </div>
        <template v-if="allowed('schedule_publish')">
          <label>
            Veröffentlichen am ({{ courseTimeZone }}, innerhalb eines Jahres)
            <UInput v-model="date" type="datetime-local" class="w-full" />
          </label>
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            :disabled="!scheduled"
            @click="pending = { kind: 'schedule_publish', date }"
          >
            Veröffentlichung planen
          </UButton>
        </template>
        <PortalDisclosure
          v-if="allowed('restore') && data.versions.length"
          label="Frühere Veröffentlichung wiederherstellen"
        >
          <USelect
            :model-value="toSelectValue(selected)"
            :items="versionItems"
            value-key="value"
            label-key="label"
            aria-label="Frühere Version"
            class="w-full"
            @update:model-value="selected = fromSelectValue($event)"
          />
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            :disabled="!selected"
            @click="pending = { kind: 'restore', source: Number(selected) }"
          >
            Als Entwurf wiederherstellen
          </UButton>
        </PortalDisclosure>
      </template>
    </template>
    <CourseStudioPreview
      v-if="previewOpen && lesson"
      v-model:open="previewOpen"
      :lesson="lesson"
      :body-markdown="bodyText"
    />
  </div>
</template>
