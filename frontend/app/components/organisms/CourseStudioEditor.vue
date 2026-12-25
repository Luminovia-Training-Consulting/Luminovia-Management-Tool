<script setup lang="ts">
import { computed, nextTick, ref, shallowRef, watch } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import CourseStudioBlocksEditor from '~/components/organisms/CourseStudioBlocksEditor.vue'
import CourseStudioToolbar from '~/components/organisms/CourseStudioToolbar.vue'
import {
  actions,
  mayEdit,
  reviewLabels,
  scheduledInstant,
  lessonText,
  paragraphs,
  curriculum,
  type Curriculum,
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
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'

const props = defineProps<{ room: CourseWorkspace; data: Studio }>()
const emit = defineEmits<{ change: [action: StudioChange] }>()
const initial = shallowRef<Curriculum>(props.data.draft_content ?? props.data.published_content)
const draft = ref<Curriculum>(structuredClone(initial.value))
const moduleIndex = ref('0')
const lessonIndex = ref('0')
const date = ref('')
const selected = ref('')
const pending = ref<StudioChange>()
const bodyWrapRef = ref<HTMLElement | null>(null)
watch(
  () =>
    [
      props.room.id,
      props.data.draft_version,
      props.data.published_version,
      props.data.review?.state ?? null,
      props.data.review?.publish_at ?? null,
    ] as const,
  () => {
    const nextInitial = props.data.draft_content ?? props.data.published_content
    initial.value = nextInitial
    draft.value = structuredClone(nextInitial)
    moduleIndex.value = '0'
    lessonIndex.value = '0'
    date.value = ''
    selected.value = ''
    pending.value = undefined
  },
)
const active = computed(() => draft.value.modules[Number(moduleIndex.value)])
const lesson = computed(() => active.value?.lessons[Number(lessonIndex.value)])
const canEditBody = computed(() => Boolean(lesson.value && editableRichLesson(lesson.value.body)))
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
const text = computed({
  get: () => {
    if (!lesson.value) return ''
    return canEditBody.value ? richDocToMarkdown(lesson.value.body) : lessonText(lesson.value.body)
  },
  set: (value) => {
    if (lesson.value) lesson.value.body = markdownToRichDoc(value)
  },
})
const dirty = computed(() => JSON.stringify(initial.value) !== JSON.stringify(draft.value))
const valid = computed(() => curriculum.safeParse(draft.value).success)
const allowed = (kind: StudioChange['kind']) => mayEdit(props.room, props.data, kind)
const scheduled = computed(() => {
  try {
    return !!scheduledInstant(date.value)
  } catch {
    return false
  }
})
function selectModule(index: string) {
  moduleIndex.value = index
  lessonIndex.value = '0'
}
function addModule() {
  selectModule(String(draft.value.modules.length))
  draft.value.modules.push({ id: crypto.randomUUID(), title: 'Neues Modul', description: '', lessons: [] })
}
function addLesson() {
  if (!active.value) return
  lessonIndex.value = String(active.value.lessons.length)
  active.value.lessons.push({
    id: crypto.randomUUID(),
    title: 'Neue Lektion',
    duration_minutes: 0,
    objectives: '',
    body: paragraphs(''),
  })
}
async function formatBody(action: FormatAction, href?: string) {
  if (!lesson.value || !canEditBody.value) return
  const el = bodyWrapRef.value?.querySelector('textarea') ?? null
  const current = text.value
  const start = el?.selectionStart ?? current.length
  const end = el?.selectionEnd ?? current.length
  const next = applyMarkdownFormat(current, start, end, action, href)
  text.value = next.text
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
    <p>Entwurf {{ data.draft_version }} · Veröffentlichung {{ data.published_version }}</p>
    <p v-if="data.review">{{ reviewLabels[data.review.state] }} {{ data.review.publish_at }}</p>
    <div v-if="pending" class="grid gap-2" role="group" aria-label="Änderung bestätigen">
      <p>
        {{ actions[pending.kind] }}?
        <span v-if="pending.kind === 'restore'">
          Version {{ pending.source }} ersetzt den aktuellen Entwurf.
        </span>
        <span v-if="pending.kind === 'schedule_publish'">{{ pending.date }} (Ortszeit)</span>
      </p>
      <UButton @click="emit('change', pending)">Verbindlich bestätigen</UButton>
      <UButton color="neutral" variant="outline" @click="pending = undefined">Abbrechen</UButton>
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
        <UButton color="neutral" variant="outline" :disabled="draft.modules.length >= 40" @click="addModule">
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
              @update:model-value="lessonIndex = fromSelectValue($event) || '0'"
            />
          </label>
          <UButton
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
              <UTextarea v-model="text" :rows="8" maxlength="20000" class="w-full" />
              <p class="text-xs text-muted">
                Markdown-Formatierung (**fett**, *kursiv*, ## Überschrift, - Liste, `Code`, [Text](URL)).
              </p>
            </div>
            <div v-else>
              <p class="text-muted">Formatierter Inhalt bleibt unverändert.</p>
              <p class="whitespace-pre-wrap">{{ text }}</p>
            </div>
            <CourseStudioBlocksEditor
              :blocks="lesson.blocks"
              :material-ids="lesson.material_ids"
              :resources="room.resources"
              :disabled="!allowed('save_draft')"
              @update:blocks="
                (next) => {
                  if (!lesson) return
                  if (next) lesson.blocks = next
                  else delete lesson.blocks
                }
              "
              @update:material-ids="
                (next) => {
                  if (!lesson) return
                  if (next) lesson.material_ids = next
                  else delete lesson.material_ids
                }
              "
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
        <p v-if="!valid" class="text-danger" role="alert">Titel, Dauer und Größe des Entwurfs prüfen.</p>
        <UButton :disabled="!valid" @click="emit('change', { kind: 'save_draft', content: draft })">
          Entwurf speichern
        </UButton>
      </template>
      <template v-else>
        <div class="flex flex-wrap gap-2">
          <template
            v-for="kind in [
              'request_review',
              'approve_review',
              'return_review',
              'cancel_review',
              'publish',
            ] as const"
            :key="kind"
          >
            <UButton v-if="allowed(kind)" color="neutral" variant="outline" @click="pending = { kind }">
              {{ actions[kind] }}
            </UButton>
          </template>
        </div>
        <template v-if="allowed('schedule_publish')">
          <label>
            Veröffentlichen am (Ortszeit, innerhalb eines Jahres)
            <UInput v-model="date" type="datetime-local" class="w-full" />
          </label>
          <UButton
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
  </div>
</template>
