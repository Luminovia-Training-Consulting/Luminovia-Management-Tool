<script setup lang="ts">
import { ref } from 'vue'
import { taskFields, taskPayload, type Task, type Change } from '~/lib/course-assignments'
import Input from '~/components/ui/Input.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Button from '~/components/ui/Button.vue'
import AssignmentRubric from '~/components/molecules/AssignmentRubric.vue'
const props = defineProps<{ task?: Task; zone: string; disabled: boolean }>()
const emit = defineEmits<{ change: [item: Change]; cancel: [] }>()
const form = ref(taskFields(props.zone, props.task))
const failed = ref(false)
const id = props.task?.assignment_id ?? crypto.randomUUID()
function submit() {
  try {
    emit('change', { action: 'save', id, payload: taskPayload(form.value, props.zone, props.task) })
  } catch {
    failed.value = true
  }
}
</script>
<template>
  <form @submit.prevent="submit">
    <fieldset class="grid min-w-0 gap-3" :disabled="disabled">
      <legend class="pb-2 font-semibold">{{ task ? 'Aufgabe bearbeiten' : 'Neue Aufgabe' }}</legend>
      <label>Titel<Input v-model="form.title" required maxlength="160" /></label>
      <label>Aufgabenstellung<Textarea v-model="form.instructions" required maxlength="8000" /></label>
      <label>Abgabe bis · {{ zone }}<Input type="datetime-local" v-model="form.due_at" required /></label>
      <label
        >Maximale Versuche<Input type="number" v-model="form.max_attempts" min="1" max="10" required
      /></label>
      <AssignmentRubric v-model="form.rubric" />
      <p v-if="failed" role="alert" class="text-danger">
        Bitte Frist und Bewertung prüfen. Verwende eindeutige Bezeichnungen und aufsteigende Punktzahlen ab
        null.
      </p>
      <Button type="submit">Aufgabe als Entwurf speichern</Button>
      <Button variant="ghost" @click="emit('cancel')">Abbrechen</Button>
    </fieldset>
  </form>
</template>
