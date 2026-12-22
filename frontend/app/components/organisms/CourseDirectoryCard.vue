<script setup lang="ts">
import { RefreshCw } from 'lucide-vue-next'
import { offerFilters, type CourseEntry, type CourseFailure } from '~/lib/course-library'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseRow from '~/components/molecules/CourseRow.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Select from '~/components/ui/Select.vue'

defineProps<{
  total: number
  filtered: CourseEntry[]
  selected: string
  loading: boolean
  more: boolean
  failure?: CourseFailure
  canPlan: boolean
}>()

const search = defineModel<string>('search', { required: true })
const status = defineModel<string>('status', { required: true })
const offer = defineModel<string>('offer', { required: true })

defineEmits<{
  refresh: []
  select: [id: string]
  retry: []
  loadMore: []
}>()
</script>

<template>
  <section class="grid min-w-0 flex-1 gap-5" aria-label="Kursübersicht">
    <Card
      class="grid gap-4 rounded-3xl bg-linear-to-br from-calendar-slate/20 via-card to-card p-5 shadow-xs sm:p-6"
    >
      <div class="flex items-start justify-between gap-3">
        <div class="grid gap-1">
          <h2 class="font-display text-2xl font-bold tracking-tight">Kursübersicht</h2>
          <p class="text-sm text-muted-foreground" aria-live="polite">
            {{ filtered.length }} von {{ total }} geladenen Kursen
          </p>
        </div>
        <Button
          size="icon"
          variant="outline"
          class="shrink-0 rounded-full"
          aria-label="Kurse aktualisieren"
          :disabled="loading"
          @click="$emit('refresh')"
        >
          <RefreshCw aria-hidden="true" />
        </Button>
      </div>
      <slot name="removal" />
      <div class="flex flex-wrap gap-2">
        <slot v-if="canPlan" name="actions" />
        <slot name="export" />
      </div>
      <div class="grid gap-2 sm:grid-cols-2 xl:grid-cols-[minmax(0,1fr)_auto_auto]">
        <SearchField
          v-model="search"
          class="sm:col-span-2 xl:col-span-1"
          label="Geladene Kurse durchsuchen"
          placeholder="Kurs, Firma, Ort oder Auftrag suchen"
        />
        <Select v-model="status" aria-label="Kursstatus">
          <option value="all">Alle Status</option>
          <option value="published">Veröffentlicht</option>
          <option value="draft">Entwurf</option>
          <option value="archived">Archiviert</option>
        </Select>
        <Select v-model="offer" aria-label="Auftragsstatus">
          <option value="all">Alle Aufträge</option>
          <option v-for="(label, key) in offerFilters" :key="key" :value="key">{{ label }}</option>
        </Select>
      </div>
    </Card>
    <ul v-if="filtered.length" class="grid grid-cols-[repeat(auto-fill,minmax(min(100%,17rem),1fr))] gap-4">
      <li v-for="entry in filtered" :key="entry.row.id" class="min-w-0">
        <CourseRow :entry="entry" :active="entry.row.id === selected" @select="$emit('select', $event)" />
      </li>
    </ul>
    <AsyncState v-if="failure" :state="failure" @retry="$emit('retry')" />
    <AsyncState v-else-if="loading" state="loading" />
    <AsyncState
      v-else-if="!filtered.length"
      state="empty"
      :message="
        search || status !== 'all' || offer !== 'all'
          ? 'Kein Treffer in den geladenen Kursen.'
          : 'Keine Kurse verfügbar.'
      "
    />
    <footer v-if="more && !loading && !failure" class="flex justify-center">
      <Button variant="outline" class="rounded-full" @click="$emit('loadMore')">Weitere Kurse laden</Button>
    </footer>
  </section>
</template>
