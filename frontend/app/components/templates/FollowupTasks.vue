<script setup lang="ts">
import { shallowRef, ref, onScopeDispose } from 'vue'
import { dateTime } from '../../../shared/courses/dates'
import { adminFailure, type AdminContext } from '~/lib/admin'
import {
  readTask,
  updateTask,
  listFollowups,
  states,
  actions,
  type Task,
  type Followups,
} from '~/lib/closeout'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ ctx: AdminContext; taskId?: string; escalation: boolean }>()
const controller = new AbortController()
onScopeDispose(() => controller.abort())
const ctx = { ...props.ctx, signal: AbortSignal.any([controller.signal, props.ctx.signal]) }
const task = shallowRef<Task>(),
  page = shallowRef<Followups>()
const busy = ref(false),
  error = ref<'unavailable' | 'denied'>(),
  notice = ref('')
async function load(more = false) {
  if (busy.value) return
  busy.value = true
  error.value = undefined
  notice.value = ''
  try {
    if (props.taskId) task.value = await readTask(ctx, props.taskId, props.escalation)
    else {
      const next = await listFollowups(ctx, more ? (page.value?.next_cursor ?? null) : null)
      page.value = more && page.value ? { ...next, items: [...page.value.items, ...next.items] } : next
    }
  } catch (e) {
    error.value = adminFailure(e)
  } finally {
    busy.value = false
  }
}
async function change(state: keyof typeof actions) {
  if (!task.value || !props.taskId || busy.value) return
  busy.value = true
  try {
    task.value = await updateTask(ctx, props.taskId, props.escalation, task.value, state)
    notice.value = 'Status gespeichert.'
  } catch (e) {
    error.value = adminFailure(e)
  } finally {
    busy.value = false
  }
}
void load()
</script>
<template>
  <div class="space-y-4">
    <NuxtLink v-if="taskId" class="text-sm underline" :to="escalation ? '/control-center' : '/workbench'">{{
      escalation ? 'Zur Leitstelle' : 'Zur Aufgabenliste'
    }}</NuxtLink>
    <h1 class="text-xl font-semibold wrap-anywhere">
      {{
        error ? 'Aufgabe' : (task?.title ?? (escalation ? 'Eskalation' : 'Nachbereitung zum Kursabschluss'))
      }}
    </h1>
    <AsyncState v-if="error" :state="error" @retry="load()" />
    <Card v-else-if="task" class="grid gap-3 p-5 text-sm">
      <strong>{{ states[task.state] }}</strong>
      <p v-if="task.due_at">Fällig am {{ dateTime(task.due_at, 'de', task.time_zone) }}</p>
      <p v-if="task.description" class="whitespace-pre-wrap wrap-anywhere">{{ task.description }}</p>
      <NuxtLink
        class="underline"
        :to="
          escalation
            ? '/courses?run=' + task.course_run_id
            : '/courses/' + task.course_run_id + '/workspace#course-closeout'
        "
        >{{ escalation ? 'Zum Kurs' : 'Zum Kursabschluss' }}</NuxtLink
      >
      <Alert v-if="notice" tone="success">{{ notice }}</Alert>
      <div v-if="task.can_update" class="flex flex-wrap gap-2">
        <template v-for="(label, key) in actions" :key="key"
          ><Button v-if="task.state !== key" :disabled="busy" variant="outline" @click="change(key)">{{
            label
          }}</Button></template
        >
      </div>
    </Card>
    <template v-else-if="page">
      <AsyncState
        v-if="!page.items.length"
        state="empty"
        message="Keine offenen Aufgaben zum Kursabschluss."
      />
      <Card v-else class="divide-y p-4"
        ><NuxtLink
          v-for="row in page.items"
          :key="row.id"
          :to="{ path: '/workbench', query: { task: row.id } }"
          class="grid gap-1 py-3 text-sm wrap-anywhere hover:underline"
        >
          <strong>{{ row.title }}</strong><span>{{ row.course_title }} · {{ states[row.state] }}</span
          ><span v-if="row.due_at">Fällig am {{ dateTime(row.due_at, 'de', row.time_zone) }}</span>
        </NuxtLink></Card
      >
      <Button v-if="page.next_cursor" :disabled="busy" variant="outline" @click="load(true)"
        >Weitere Aufgaben</Button
      >
    </template>
    <AsyncState v-else state="loading" />
  </div>
</template>
