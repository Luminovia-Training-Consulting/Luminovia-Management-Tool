<script setup lang="ts">
import { ArrowLeft } from 'lucide-vue-next'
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
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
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
function stateVariant(value: keyof typeof states) {
  if (value === 'done') return 'success'
  if (value === 'cancelled') return 'destructive'
  if (value === 'doing') return 'info'
  return 'warning'
}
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
    <PageHeader
      :level="2"
      :accent="escalation ? 'pink' : 'mint'"
      :eyebrow="escalation ? 'Leitstand' : 'Kursabschluss'"
      :title="
        error ? 'Aufgabe' : (task?.title ?? (escalation ? 'Eskalation' : 'Nachbereitung zum Kursabschluss'))
      "
    >
      <template v-if="taskId" #actions>
        <Button as-child variant="outline" shape="pill">
          <NuxtLink :to="escalation ? '/control-center' : '/workbench'">
            <ArrowLeft aria-hidden="true" />{{ escalation ? 'Zur Leitstelle' : 'Zur Aufgabenliste' }}
          </NuxtLink>
        </Button>
      </template>
    </PageHeader>
    <AsyncState v-if="error" :state="error" @retry="load()" />
    <Card v-else-if="task" :accent="escalation ? 'pink' : 'mint'" class="grid gap-3 rounded-2xl p-5 text-sm">
      <div class="flex flex-wrap items-center gap-2">
        <Badge :variant="stateVariant(task.state)">{{ states[task.state] }}</Badge>
        <span v-if="task.due_at" class="text-xs text-muted-foreground tabular-nums">
          Fällig am {{ dateTime(task.due_at, 'de', task.time_zone) }}
        </span>
      </div>
      <p v-if="task.description" class="leading-relaxed whitespace-pre-wrap wrap-anywhere">
        {{ task.description }}
      </p>
      <Button as-child variant="accent" shape="pill" size="sm" class="justify-self-start">
        <NuxtLink
          :to="
            escalation
              ? '/courses?run=' + task.course_run_id
              : '/courses/' + task.course_run_id + '/workspace#course-closeout'
          "
          >{{ escalation ? 'Zum Kurs' : 'Zum Kursabschluss' }}</NuxtLink
        >
      </Button>
      <Alert v-if="notice" tone="success">{{ notice }}</Alert>
      <div v-if="task.can_update" class="flex flex-wrap gap-2">
        <template v-for="(label, key) in actions" :key="key">
          <Button
            v-if="task.state !== key"
            :disabled="busy"
            :variant="key === 'done' ? 'default' : 'outline'"
            shape="pill"
            @click="change(key)"
            >{{ label }}</Button
          >
        </template>
      </div>
    </Card>
    <template v-else-if="page">
      <AsyncState
        v-if="!page.items.length"
        state="empty"
        message="Keine offenen Aufgaben zum Kursabschluss."
      />
      <Card
        v-else
        :accent="escalation ? 'pink' : 'mint'"
        class="divide-y divide-hairline/80 overflow-hidden rounded-2xl p-0"
      >
        <NuxtLink
          v-for="row in page.items"
          :key="row.id"
          :to="{ path: '/workbench', query: { task: row.id } }"
          class="list-row-virtual flex flex-wrap items-start justify-between gap-3 px-5 py-4 text-sm transition-colors hover:bg-surface-muted/60 wrap-anywhere"
        >
          <div class="grid min-w-0 gap-1">
            <strong class="font-medium">{{ row.title }}</strong>
            <span class="text-xs text-muted-foreground">{{ row.course_title }}</span>
          </div>
          <div class="flex flex-col items-start gap-1 sm:items-end">
            <Badge :variant="stateVariant(row.state)">{{ states[row.state] }}</Badge>
            <span v-if="row.due_at" class="text-xs text-muted-foreground tabular-nums">
              Fällig am {{ dateTime(row.due_at, 'de', row.time_zone) }}
            </span>
          </div>
        </NuxtLink>
      </Card>
      <InfiniteSentinel v-if="page.next_cursor && !busy && !error" @visible="load(true)" />
    </template>
    <AsyncState v-else state="loading" />
  </div>
</template>
