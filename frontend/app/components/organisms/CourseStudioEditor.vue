<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import { computed, ref, shallowRef, watch } from 'vue'
import {
  actions,
  mayEdit,
  reviewLabels,
  scheduledInstant,
  lessonText,
  plainLesson,
  paragraphs,
  curriculum,
  type Curriculum,
  type Studio,
  type StudioChange,
} from '~/lib/course-studio'
import type { CourseWorkspace } from '~/lib/course-workspace'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import Input from '~/components/ui/Input.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
const props = defineProps<{ room: CourseWorkspace; data: Studio }>()
const emit = defineEmits<{ change: [action: StudioChange] }>()
const initial = shallowRef<Curriculum>(props.data.draft_content ?? props.data.published_content)
const draft = ref<Curriculum>(structuredClone(initial.value))
const moduleIndex = ref('0')
const lessonIndex = ref('0')
const date = ref('')
const selected = ref('')
const pending = ref<StudioChange>()
watch(
  () => [props.room.id, props.data.draft_version, props.data.published_version] as const,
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
const duration = computed({
  get: () => String(lesson.value?.duration_minutes ?? 0),
  set: (value) => {
    if (lesson.value) lesson.value.duration_minutes = value === '' ? 0 : Number(value)
  },
})
const text = computed({
  get: () => (lesson.value ? lessonText(lesson.value.body) : ''),
  set: (value) => {
    if (lesson.value) lesson.value.body = paragraphs(value)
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
</script>
<template>
  <div class="grid min-w-0 gap-3">
    <p>Entwurf {{ data.draft_version }} · Veröffentlichung {{ data.published_version }}</p>
    <p v-if="data.review">{{ reviewLabels[data.review.state] }} {{ data.review.publish_at }}</p>
    <div v-if="pending" class="grid gap-2" role="group" aria-label="Änderung bestätigen">
      <p>
        {{ actions[pending.kind] }}?
        <span v-if="pending.kind === 'restore'"
          >Version {{ pending.source }} ersetzt den aktuellen Entwurf.</span
        ><span v-if="pending.kind === 'schedule_publish'">{{ pending.date }} (Ortszeit)</span>
      </p>
      <Button @click="emit('change', pending)">Verbindlich bestätigen</Button
      ><Button variant="outline" @click="pending = undefined">Abbrechen</Button>
    </div>
    <template v-else>
      <fieldset class="grid min-w-0 gap-2" :disabled="!allowed('save_draft')">
        <label v-if="draft.modules.length"
          >Modul<Select :model-value="moduleIndex" @update:model-value="selectModule($event ?? '0')"
            ><option v-for="(row, i) in draft.modules" :key="row.id" :value="String(i)">
              {{ row.title }} {{ row.archived ? '· Archiv' : '' }}
            </option></Select
          ></label
        >
        <Button variant="outline" :disabled="draft.modules.length >= 40" @click="addModule"
          >Modul ergänzen</Button
        >
        <template v-if="active">
          <label>Modultitel<Input v-model="active.title" maxlength="150" /></label>
          <label>Beschreibung<Textarea v-model="active.description" maxlength="1000" /></label>
          <Checkbox v-model="active.archived">Modul archivieren</Checkbox>
          <label v-if="active.lessons.length"
            >Lektion<Select v-model="lessonIndex"
              ><option v-for="(row, i) in active.lessons" :key="row.id" :value="String(i)">
                {{ row.title }} {{ row.archived ? '· Archiv' : '' }}
              </option></Select
            ></label
          >
          <Button variant="outline" :disabled="active.lessons.length >= 100" @click="addLesson"
            >Lektion ergänzen</Button
          >
          <template v-if="lesson">
            <label>Lektionstitel<Input v-model="lesson.title" maxlength="150" /></label>
            <label>Minuten<Input v-model="duration" type="number" min="0" max="1440" /></label>
            <label>Lernziele<Textarea v-model="lesson.objectives" maxlength="1000" /></label>
            <label v-if="plainLesson(lesson.body)"
              >Inhalt<Textarea v-model="text" rows="8" maxlength="20000"
            /></label>
            <div v-else>
              <p class="text-muted-foreground">Formatierter Inhalt bleibt unverändert.</p>
              <p class="whitespace-pre-wrap">{{ text }}</p>
            </div>
            <Checkbox v-model="lesson.archived">Lektion archivieren</Checkbox>
          </template>
        </template>
      </fieldset>
      <template v-if="dirty">
        <p v-if="!valid" class="text-danger" role="alert">Titel, Dauer und Größe des Entwurfs prüfen.</p>
        <Button :disabled="!valid" @click="emit('change', { kind: 'save_draft', content: draft })"
          >Entwurf speichern</Button
        >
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
            ><Button v-if="allowed(kind)" variant="outline" @click="pending = { kind }">{{
              actions[kind]
            }}</Button></template
          >
        </div>
        <template v-if="allowed('schedule_publish')"
          ><label
            >Veröffentlichen am (Ortszeit, innerhalb eines Jahres)<Input
              v-model="date"
              type="datetime-local" /></label
          ><Button
            variant="outline"
            :disabled="!scheduled"
            @click="pending = { kind: 'schedule_publish', date }"
            >Veröffentlichung planen</Button
          ></template
        >
        <Disclosure
          v-if="allowed('restore') && data.versions.length"
          label="Frühere Veröffentlichung wiederherstellen"
        >
          <Select v-model="selected" aria-label="Frühere Version"
            ><option value="">Bitte wählen</option>
            <option v-for="version in data.versions" :key="version.version" :value="String(version.version)">
              Version {{ version.version }} · {{ version.module_count }} Module
            </option></Select
          ><Button
            variant="outline"
            :disabled="!selected"
            @click="pending = { kind: 'restore', source: Number(selected) }"
            >Als Entwurf wiederherstellen</Button
          >
        </Disclosure>
      </template>
    </template>
  </div>
</template>
