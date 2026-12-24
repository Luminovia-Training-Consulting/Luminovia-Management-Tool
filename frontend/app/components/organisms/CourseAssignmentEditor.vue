<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { taskFields, taskPayload, type Task, type Change } from '~/lib/course-assignments'
import AssignmentRubric from '~/components/molecules/AssignmentRubric.vue'

const props = defineProps<{
  task?: Task
  zone: string
  disabled: boolean
  conflict?: boolean
}>()
const emit = defineEmits<{ change: [item: Change]; cancel: []; reload: [] }>()

const form = ref(taskFields(props.zone, props.task))
const baseline = ref(JSON.stringify(form.value))
const failed = ref(false)
const id = ref(props.task?.assignment_id ?? crypto.randomUUID())
const loadedVersion = ref(props.task?.version ?? 0)
const dirty = computed(() => JSON.stringify(form.value) !== baseline.value)
const versionMismatch = computed(
  () => dirty.value && props.task !== undefined && props.task.version !== loadedVersion.value,
)
const stale = computed(() => versionMismatch.value || Boolean(props.conflict))

function resetForm(task?: Task, zone = props.zone) {
  const next = taskFields(zone, task)
  form.value = next
  baseline.value = JSON.stringify(next)
  id.value = task?.assignment_id ?? crypto.randomUUID()
  loadedVersion.value = task?.version ?? 0
  failed.value = false
}

watch(
  () => [props.task, props.zone] as const,
  ([nextTask, nextZone], [prevTask, prevZone]) => {
    const sameTask =
      nextTask !== undefined &&
      prevTask !== undefined &&
      nextTask.assignment_id === prevTask.assignment_id &&
      nextZone === prevZone
    if (sameTask && nextTask.version === loadedVersion.value) return
    if (sameTask && dirty.value && nextTask.version !== loadedVersion.value) return
    resetForm(nextTask, nextZone)
  },
)

function submit() {
  if (stale.value || props.disabled) return
  try {
    failed.value = false
    emit('change', { action: 'save', id: id.value, payload: taskPayload(form.value, props.zone, props.task) })
  } catch {
    failed.value = true
  }
}

function recover() {
  if (props.conflict) emit('reload')
  else resetForm(props.task, props.zone)
}
</script>
<template>
  <form class="grid min-w-0 gap-3" @submit.prevent="submit">
    <fieldset class="grid min-w-0 gap-3" :disabled="disabled">
      <legend class="pb-2 font-semibold">
        {{ task ? `Aufgabe bearbeiten · Entwurf ${loadedVersion}` : 'Neue Aufgabe' }}
      </legend>
      <p v-if="task?.published_version" class="text-xs text-muted-foreground">
        Version {{ task.published_version }} veröffentlicht
      </p>
      <label class="grid min-w-0 gap-1"
        >Titel<UInput v-model="form.title" class="w-full" required maxlength="160"
      /></label>
      <label class="grid min-w-0 gap-1"
        >Aufgabenstellung<UTextarea v-model="form.instructions" class="w-full" required maxlength="8000"
      /></label>
      <div class="grid gap-3 sm:grid-cols-2">
        <label class="grid min-w-0 gap-1"
          >Abgabe bis · {{ zone }}<UInput v-model="form.due_at" class="w-full" type="datetime-local" required
        /></label>
        <label class="grid min-w-0 gap-1"
          >Maximale Versuche<UInput
            :model-value="form.max_attempts"
            class="w-full"
            type="number"
            min="1"
            max="10"
            required
            @update:model-value="form.max_attempts = String($event ?? '')"
        /></label>
      </div>
      <AssignmentRubric v-model="form.rubric" />
      <p v-if="failed" role="alert" class="text-danger">
        Bitte Frist und Bewertung prüfen. Verwende eindeutige Bezeichnungen und aufsteigende Punktzahlen ab
        null.
      </p>
      <div class="flex flex-wrap gap-2">
        <UButton type="submit" :disabled="disabled || stale">Aufgabe als Entwurf speichern</UButton>
        <UButton
          v-if="task && task.published_version !== task.version"
          type="button"
          color="neutral"
          variant="soft"
          :disabled="disabled || stale || dirty"
          @click="emit('change', { action: 'publish' })"
          >Veröffentlichen</UButton
        >
        <UButton type="button" color="neutral" variant="ghost" :disabled="disabled" @click="emit('cancel')"
          >Abbrechen</UButton
        >
      </div>
      <p
        v-if="task && task.published_version !== task.version && dirty"
        class="text-xs text-muted-foreground"
      >
        Speichere zuerst deine Änderungen, bevor du diese Version veröffentlichst.
      </p>
    </fieldset>
    <div v-if="stale" role="alert" class="grid gap-2 rounded-lg border border-destructive/40 p-3 text-sm">
      <p class="text-danger">
        Die Aufgabe wurde zwischenzeitlich geändert (Versionskonflikt). Bitte lade den aktuellen Stand und
        prüfe deine Eingaben.
      </p>
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="justify-self-start"
        :disabled="disabled"
        @click="recover"
        >Aktuellen Stand übernehmen</UButton
      >
    </div>
  </form>
</template>
