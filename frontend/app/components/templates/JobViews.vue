<script setup lang="ts">
import { ref, watch } from 'vue'
import { useScopedAction } from '~/composables/useScopedAction'
import { saveView, views, removeView, type SavedJobView } from '~/lib/job-management'
import { discoveryFilters, type JobFilters } from '~/lib/jobs'
import { readTopics } from '~/lib/profile'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ search: string; history: boolean; invalid: boolean }>()
const filters = defineModel<JobFilters>({ required: true })
defineEmits<{ apply: [view: SavedJobView] }>()
const open = ref(false),
  showTopics = ref(false)
const { run, state, data, busy, error, retry } = useScopedAction(
  () => (open.value ? 'views' : undefined),
  (rpc) => views(rpc),
)
const topics = useScopedAction(
  () => (showTopics.value ? 'topics' : undefined),
  (_, ctx) => readTopics(ctx.client, ctx.session, ctx.signal),
)
const name = ref(''),
  confirmation = ref<{ kind: 'save' | 'delete'; view: SavedJobView }>()
watch(data, () => {
  name.value = ''
  confirmation.value = undefined
})
function toggle(e: Event) {
  open.value = (e.currentTarget as HTMLDetailsElement).open
}
function toggleTopics(e: Event) {
  showTopics.value = (e.currentTarget as HTMLDetailsElement).open
}
function save() {
  const change = confirmation.value
  void run(
    async (rpc, current, key) => {
      if (change?.kind === 'delete') {
        await removeView(rpc, change.view)
        return current.filter((v) => v.id !== change.view.id)
      }
      const result = await saveView(
        rpc,
        change?.view,
        change?.view.name ?? name.value,
        discoveryFilters(props.search, props.history, filters.value),
        key,
      )
      return [result, ...current.filter((v) => v.id !== result.id)]
    },
    (result) => (data.value = result),
  )
}
function topic(id: string) {
  const ids = filters.value.topic_ids
  filters.value = {
    ...filters.value,
    topic_ids: ids.includes(id) ? ids.filter((item) => item !== id) : [...ids, id],
  }
}
</script>
<template>
  <div class="grid min-w-0 gap-2 sm:grid-cols-2">
    <details class="min-w-0 space-y-3 rounded-lg border p-3 text-sm" @toggle="toggleTopics">
      <summary class="cursor-pointer font-medium">Themen ({{ filters.topic_ids.length }}/20)</summary>
      <AsyncState v-if="!topics.data.value" :state="topics.state.value" @retry="topics.retry.value++" />
      <div v-else class="flex max-h-60 flex-wrap gap-2 overflow-auto">
        <Button
          v-for="row in topics.data.value.filter((t) => !t.archived_at || filters.topic_ids.includes(t.id))"
          :key="row.id"
          size="sm"
          class="max-w-full"
          :aria-pressed="filters.topic_ids.includes(row.id)"
          :disabled="!filters.topic_ids.includes(row.id) && filters.topic_ids.length >= 20"
          :variant="filters.topic_ids.includes(row.id) ? 'default' : 'outline'"
          @click="topic(row.id)"
          ><span class="truncate">{{ row.label_de }}</span></Button
        >
      </div>
      <p class="text-muted-foreground">Anschließend oben auf „Suchen“ klicken.</p>
    </details>
    <details class="min-w-0 space-y-3 rounded-lg border p-3 text-sm" @toggle="toggle">
      <summary class="cursor-pointer font-medium">Gespeicherte Ansichten</summary>
      <AsyncState v-if="!data" :state="state" @retry="retry++" />
      <template v-else-if="confirmation">
        <p class="wrap-anywhere">
          „{{ confirmation.view.name }}“
          {{ confirmation.kind === 'save' ? 'mit den aktuellen Filtern überschreiben' : 'löschen' }}?
        </p>
        <div class="flex flex-wrap gap-2">
          <Button :disabled="busy || (confirmation.kind === 'save' && invalid)" @click="save"
            >Bestätigen</Button
          >
          <Button variant="outline" :disabled="busy" @click="confirmation = undefined">Abbrechen</Button>
        </div>
      </template>
      <template v-else>
        <form v-if="data.length < 20" class="flex flex-wrap gap-2" @submit.prevent="save">
          <Input
            v-model="name"
            aria-label="Name der Ansicht"
            placeholder="Name der Ansicht"
            maxlength="80"
            required
          />
          <Button type="submit" :disabled="busy || invalid || !name.trim()">Aktuelle Filter speichern</Button>
        </form>
        <div v-for="row in data" :key="row.id" class="flex flex-wrap gap-1">
          <Button
            variant="secondary"
            size="sm"
            class="max-w-full"
            :disabled="busy"
            @click="$emit('apply', row)"
            ><span class="truncate">{{ row.name }}</span></Button
          >
          <Button
            variant="ghost"
            size="sm"
            :disabled="busy || invalid"
            @click="confirmation = { kind: 'save', view: row }"
            >Überschreiben</Button
          >
          <Button
            variant="ghost"
            size="sm"
            :disabled="busy"
            @click="confirmation = { kind: 'delete', view: row }"
            >Löschen</Button
          >
        </div>
      </template>
      <p v-if="error" role="alert">{{ error }}</p>
    </details>
  </div>
</template>
