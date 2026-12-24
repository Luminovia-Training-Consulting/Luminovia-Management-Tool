<script setup lang="ts">
import { ref, watch } from 'vue'
import { useScopedAction } from '~/composables/useScopedAction'
import { saveView, views, removeView, type SavedJobView } from '~/lib/job-management'
import { discoveryFilters, type JobFilters } from '~/lib/jobs'
import { readTopics } from '~/lib/profile'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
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
function toggle(value: boolean) {
  open.value = value
}
function toggleTopics(value: boolean) {
  showTopics.value = value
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
    <PortalDisclosure
      :open="showTopics"
      :label="`Themen (${filters.topic_ids.length}/20)`"
      class="min-w-0 rounded-lg text-sm"
      content-class="min-w-0 space-y-3"
      @toggle="toggleTopics"
    >
      <AsyncState v-if="!topics.data.value" :state="topics.state.value" @retry="topics.retry.value++" />
      <div v-else class="flex max-h-60 min-w-0 flex-wrap gap-2 overflow-auto">
        <UButton
          v-for="row in topics.data.value.filter((t) => !t.archived_at || filters.topic_ids.includes(t.id))"
          :key="row.id"
          size="sm"
          class="min-w-0 max-w-full"
          :aria-pressed="filters.topic_ids.includes(row.id)"
          :disabled="!filters.topic_ids.includes(row.id) && filters.topic_ids.length >= 20"
          :color="filters.topic_ids.includes(row.id) ? 'primary' : 'neutral'"
          :variant="filters.topic_ids.includes(row.id) ? 'solid' : 'outline'"
          @click="topic(row.id)"
          ><span class="truncate">{{ row.label_de }}</span></UButton
        >
      </div>
      <p class="text-muted-foreground">Anschließend oben auf „Suchen“ klicken.</p>
    </PortalDisclosure>
    <PortalDisclosure
      :open="open"
      label="Gespeicherte Ansichten"
      class="min-w-0 rounded-lg text-sm"
      content-class="min-w-0 space-y-3"
      @toggle="toggle"
    >
      <AsyncState v-if="!data" :state="state" @retry="retry++" />
      <template v-else-if="confirmation">
        <p class="wrap-anywhere">
          „{{ confirmation.view.name }}“
          {{ confirmation.kind === 'save' ? 'mit den aktuellen Filtern überschreiben' : 'löschen' }}?
        </p>
        <div class="flex flex-wrap gap-2">
          <UButton
            color="primary"
            variant="solid"
            :disabled="busy || (confirmation.kind === 'save' && invalid)"
            @click="save"
            >Bestätigen</UButton
          >
          <UButton color="neutral" variant="outline" :disabled="busy" @click="confirmation = undefined"
            >Abbrechen</UButton
          >
        </div>
      </template>
      <template v-else>
        <form v-if="data.length < 20" class="flex min-w-0 flex-wrap gap-2" @submit.prevent="save">
          <UInput
            :model-value="name"
            class="min-w-40 flex-1"
            aria-label="Name der Ansicht"
            placeholder="Name der Ansicht"
            maxlength="80"
            required
            @update:model-value="name = String($event ?? '')"
          />
          <UButton type="submit" color="primary" variant="solid" :disabled="busy || invalid || !name.trim()"
            >Aktuelle Filter speichern</UButton
          >
        </form>
        <div v-for="row in data" :key="row.id" class="flex min-w-0 flex-wrap items-center gap-1">
          <UButton
            color="neutral"
            variant="soft"
            size="sm"
            class="min-w-0 max-w-full"
            :disabled="busy"
            @click="$emit('apply', row)"
            ><span class="truncate">{{ row.name }}</span></UButton
          >
          <UButton
            color="neutral"
            variant="ghost"
            size="sm"
            :disabled="busy || invalid"
            @click="confirmation = { kind: 'save', view: row }"
            >Überschreiben</UButton
          >
          <UButton
            color="neutral"
            variant="ghost"
            size="sm"
            :disabled="busy"
            @click="confirmation = { kind: 'delete', view: row }"
            >Löschen</UButton
          >
        </div>
      </template>
      <p v-if="error" role="alert" class="text-danger wrap-anywhere">{{ error }}</p>
    </PortalDisclosure>
  </div>
</template>
