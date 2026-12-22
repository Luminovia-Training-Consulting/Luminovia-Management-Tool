<script setup lang="ts">
import { RefreshCw } from 'lucide-vue-next'
import { offerFilters, type CourseEntry, type CourseFailure } from '~/lib/course-library'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseRow from '~/components/molecules/CourseRow.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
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
  <section class="grid min-w-0 flex-1 gap-6" aria-label="Kursübersicht">
    <PageHeader
      :level="2"
      accent="peach"
      title="Kursübersicht"
      description="Durchführungen filtern, planen und direkt in den Kursraum wechseln."
    >
      <template #actions>
        <span
          class="rounded-full bg-card/80 px-3 py-1.5 text-xs font-semibold tabular-nums text-muted-foreground ring-1 ring-hairline/80"
          aria-live="polite"
        >
          {{ filtered.length }} von {{ total }} geladenen Kursen
        </span>
        <Button
          size="icon"
          variant="tinted"
          shape="pill"
          class="shrink-0"
          aria-label="Kurse aktualisieren"
          :disabled="loading"
          @click="$emit('refresh')"
        >
          <RefreshCw aria-hidden="true" />
        </Button>
      </template>
    </PageHeader>
    <slot name="removal" />
    <Card accent="blue" class="grid gap-3 rounded-2xl p-4">
      <div v-if="canPlan || $slots.export" class="flex flex-wrap items-center gap-2">
        <slot v-if="canPlan" name="actions" />
        <slot name="export" />
      </div>
      <div class="grid gap-3 sm:grid-cols-2 xl:grid-cols-[minmax(0,1fr)_auto_auto]">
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
      <Button variant="outline" shape="pill" @click="$emit('loadMore')">Weitere Kurse laden</Button>
    </footer>
  </section>
</template>
