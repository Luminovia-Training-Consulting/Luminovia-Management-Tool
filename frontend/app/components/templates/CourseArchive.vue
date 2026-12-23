<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { archivePage, applyArchive } from '~/lib/course-archive'
import { courseTime, type CourseSummary } from '~/lib/course-library'
import Dialog from '~/components/ui/Dialog.vue'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Select from '~/components/ui/Select.vue'
import Button from '~/components/ui/Button.vue'
const props = defineProps<{ rows?: CourseSummary[] }>()
const emit = defineEmits<{ changed: [] }>()
const open = ref(false)
const source = ref('active')
const archived = computed(() => source.value === 'archive')
const offset = ref(0)
const selected = shallowRef<string[]>([])
const review = ref(false)
watch([open, source], () => (offset.value = 0), { flush: 'sync' })
const { value, status, reload, save, busy, notice, warning } = useCourseQuery(
  () =>
    open.value
      ? JSON.stringify([
          source.value,
          offset.value,
          props.rows?.map((r) => [r.id, r.published, r.archived_at, r.organisation_id]),
        ])
      : '',
  (ctx) => archivePage(ctx, archived.value, offset.value, props.rows),
)
watch(
  value,
  () => {
    selected.value = []
    review.value = false
  },
  { flush: 'sync' },
)
const items = computed(() => value.value?.items.filter((row) => selected.value.includes(row.id)) ?? [])
function toggle(id: string, checked: boolean) {
  selected.value = checked ? [...selected.value, id] : selected.value.filter((key) => key !== id)
}
function selectAll() {
  if (!value.value) return
  selected.value = value.value.items.map((row) => row.id)
}
function clearSelection() {
  selected.value = []
}
async function confirm() {
  if (!review.value || busy.value || warning.value || items.value.length < 2) return
  await save(
    (ctx) => applyArchive(ctx, items.value, !archived.value),
    archived.value ? 'Kurse wiederhergestellt.' : 'Kurse archiviert.',
  )
  if (notice.value) {
    offset.value = 0
    emit('changed')
  }
}
</script>
<template>
  <Button variant="outline" shape="pill" @click="open = true">Kursarchiv</Button>
  <Dialog
    v-model:open="open"
    class="max-h-[90dvh] w-[min(56rem,calc(100%-2rem))]"
    title="Kursarchiv"
    description="Wähle mindestens zwei Durchführungen auf derselben Seite. Der Veröffentlichungsstatus bleibt erhalten."
  >
    <div class="grid gap-3 text-sm">
      <Select v-model="source" aria-label="Archivstatus" :disabled="busy || review">
        <option value="active">Aktuelle Kurse</option>
        <option value="archive">Archivierte Kurse</option></Select
      >
      <p v-if="rows" class="text-xs text-muted-foreground">Aus den geladenen Kursen der Übersicht.</p>
      <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
      <AsyncState v-if="!value" :state="status" @retry="reload" />
      <template v-else>
        <Alert v-if="!value.items.length" tone="info" role="status"
          >Keine Durchführungen auf dieser Seite.</Alert
        >
        <div v-else-if="!review" class="flex flex-wrap items-center justify-between gap-2">
          <span class="text-xs text-muted-foreground tabular-nums">{{ selected.length }} ausgewählt</span>
          <div class="flex flex-wrap gap-2">
            <Button
              variant="outline"
              size="sm"
              shape="pill"
              :disabled="busy || !!warning || selected.length === value.items.length"
              @click="selectAll"
              >Alle auswählen</Button
            >
            <Button
              variant="ghost"
              size="sm"
              shape="pill"
              :disabled="busy || !selected.length"
              @click="clearSelection"
              >Auswahl leeren</Button
            >
          </div>
        </div>
        <ul class="divide-y divide-hairline/80">
          <li v-for="row in review ? items : value.items" :key="row.id" class="py-2.5">
            <Checkbox
              :model-value="selected.includes(row.id)"
              :disabled="busy || review || !!warning"
              @update:model-value="toggle(row.id, $event)"
            >
              <span class="font-medium wrap-anywhere">{{ row.title }}</span><span
                class="block text-xs text-muted-foreground tabular-nums"
                >{{ row.organisation_name }} · {{ row.published ? 'Veröffentlicht' : 'Entwurf' }} ·
                {{ row.starts_at ? courseTime(row.starts_at, row.time_zone) : 'Ohne Termin' }}</span
              >
            </Checkbox>
          </li>
        </ul>
        <template v-if="review">
          <Alert tone="warning">
            {{
              archived
                ? 'Veröffentlichte Kurse werden wieder sichtbar.'
                : 'Offene oder besetzte Aufträge können die Archivierung verhindern.'
            }}
          </Alert>
          <div class="flex flex-wrap gap-2">
            <Button variant="outline" shape="pill" :disabled="busy" @click="review = false"
              >Auswahl ändern</Button
            >
            <Button shape="pill" class="tabular-nums" :disabled="busy || !!warning" @click="confirm"
              >{{ items.length }} Kurse {{ archived ? 'wiederherstellen' : 'archivieren' }}</Button
            >
          </div>
        </template>
        <template v-else>
          <div class="flex justify-between gap-2">
            <Button v-if="offset" variant="outline" shape="pill" @click="offset -= 50">Vorherige Seite</Button
            ><Button v-if="value.has_more" variant="outline" shape="pill" @click="offset += 50"
              >Nächste Seite</Button
            >
          </div>
          <Button
            shape="pill"
            class="tabular-nums"
            :disabled="items.length < 2 || !!warning"
            @click="review = true"
            >Auswahl prüfen ({{ items.length }})</Button
          >
        </template>
      </template>
    </div>
  </Dialog>
</template>
