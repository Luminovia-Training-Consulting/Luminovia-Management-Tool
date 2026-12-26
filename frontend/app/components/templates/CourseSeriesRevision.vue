<script setup lang="ts">
import { ref, shallowRef, watch } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import {
  readSeries,
  editPatterns,
  revisionRequest,
  reviseSeries,
  type Conflict,
  type Revision,
  type Snapshot,
} from '~/lib/course-revision'
import { isConflictError } from '~/lib/course-planning'
import { getDateTimeFormatter } from '~/lib/format-cache'
import { invalidateDomainQueries } from '~/lib/query-client'

const props = defineProps<{ run: string; disabled?: boolean }>()
const emit = defineEmits<{ changed: [] }>()
const open = ref(false)
const { value, status, reload, reloadAndWait, busy, transfer, transferError } = useCourseQuery(
  () => (open.value && !props.disabled ? props.run : ''),
  (ctx) => readSeries(ctx, props.run),
  { cacheKey: 'course:series-revision' },
)
const edits = ref<ReturnType<typeof editPatterns>>([])
const review = shallowRef<Revision>()
const invalid = ref(false)
const conflicts = shallowRef<Conflict[]>([])
const conflictNotice = ref('')
let preserveEditsOnReload = false

watch(value, (series) => {
  if (!series) {
    edits.value = []
    review.value = undefined
    invalid.value = false
    conflicts.value = []
    preserveEditsOnReload = false
    return
  }
  const fresh = editPatterns(series)
  if (preserveEditsOnReload && edits.value.length) {
    const previousById = new Map(edits.value.map((item) => [item.id, item]))
    edits.value = fresh.map((item) => {
      const prev = previousById.get(item.id)
      const stillEditable = series.runs.some((entry) => entry.id === item.id && entry.editable)
      if (!prev || !stillEditable) return item
      return { ...prev, selected: prev.selected && stillEditable }
    })
    preserveEditsOnReload = false
  } else {
    edits.value = fresh
    conflictNotice.value = ''
  }
  review.value = undefined
  invalid.value = false
  conflicts.value = []
})

function readOnlyReason(entry: Snapshot['runs'][number]): string {
  if (!entry.sessions.length) return 'Schreibgeschützt · Keine Termine hinterlegt'
  const now = Date.now()
  if (entry.sessions.some((slot) => Date.parse(slot.starts_at) <= now)) {
    return 'Schreibgeschützt · Bereits begonnene oder vergangene Termine'
  }
  return 'Schreibgeschützt · Veröffentlicht, archiviert, besetzt oder bereits verknüpft'
}

function back() {
  review.value = undefined
  conflicts.value = []
  conflictNotice.value = ''
}

function submit() {
  if (!value.value || props.disabled || busy.value || transferError.value) return
  const confirmation = review.value
  let request: Revision
  try {
    request = confirmation ?? revisionRequest(value.value, props.run, edits.value)
  } catch {
    invalid.value = true
    return
  }
  invalid.value = false
  conflictNotice.value = ''
  void transfer(async (ctx) => {
    try {
      const result = await reviseSeries(ctx, request, !!confirmation)
      conflicts.value = result.conflicts
      review.value = request
      if (confirmation && result.run_ids.length) {
        invalidateDomainQueries(
          `course-detail:${props.run}`,
          ...result.run_ids.map((id) => `course-detail:${id}`),
          'course-list:',
          'course-facets',
          'course-readiness-batch:',
          'course:series-revision',
          'agenda',
          'orders:',
          'dashboard',
        )
        open.value = false
        emit('changed')
      }
    } catch (error) {
      if (isConflictError(error)) {
        preserveEditsOnReload = true
        await reloadAndWait()
        conflictNotice.value =
          'Die Serie wurde zwischenzeitlich geändert. Die aktuelle Revision wurde automatisch geladen – deine Eingaben blieben erhalten. Bitte erneut prüfen und speichern.'
        return
      }
      throw error
    }
  }, 'Die Serie konnte nicht bestätigt werden. Bitte vor einem neuen Versuch den Stand aktualisieren.')
}

function format(slot: { starts_at: string; ends_at: string }) {
  return getDateTimeFormatter('de-DE', {
    timeZone: value.value?.time_zone,
    timeStyle: 'short',
    dateStyle: 'medium',
  }).formatRange(new Date(slot.starts_at), new Date(slot.ends_at))
}
</script>
<template>
  <UButton class="mt-3" color="neutral" variant="outline" :disabled="disabled" @click="open = true"
    >Kursserie prüfen</UButton
  >
  <UModal
    :open="open"
    :dismissible="!busy"
    :close="!busy"
    title="Kursserie"
    description="Nur unveröffentlichte Entwürfe ohne geschützte oder vergangene Termine lassen sich ändern."
    :ui="{
      content: 'max-h-[92dvh] w-[min(60rem,calc(100%-2rem))] max-w-none',
      body: 'min-h-0 flex-1 overflow-y-auto p-5',
    }"
    @update:open="
      (v) => {
        if (!busy) open = v
      }
    "
  >
    <template #body>
      <AsyncState v-if="value === undefined" :state="status" @retry="reload" />
      <UAlert
        v-else-if="!value"
        color="info"
        variant="subtle"
        role="status"
        description="Dieser Kurs gehört zu keiner sichtbaren Serie."
      />
      <form v-else class="grid min-w-0 gap-4 text-sm" @submit.prevent="submit">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <UBadge color="neutral" variant="soft">Zeitzone · {{ value.time_zone }}</UBadge>
          <UBadge color="neutral" variant="outline">{{ value.runs.length }} Durchläufe</UBadge>
        </div>
        <UAlert
          v-if="conflictNotice"
          color="warning"
          variant="subtle"
          role="status"
          :description="conflictNotice"
        />
        <div class="grid gap-3">
          <fieldset
            v-for="(edit, i) in edits"
            :key="edit.id"
            class="grid min-w-0 gap-3 rounded-xl border border-hairline/90 bg-default/60 p-4"
            :disabled="busy || !!review || !!transferError"
          >
            <legend class="flex items-center gap-2 px-1 font-display font-semibold">
              <span>Durchlauf {{ i + 1 }}</span>
              <UBadge v-if="edit.id === run" color="info" variant="subtle">geöffnet</UBadge>
            </legend>
            <PortalDisclosure>
              <template #summary>Bisherige Termine ({{ value.runs[i]?.sessions.length ?? 0 }})</template>
              <ul class="grid gap-1 pt-2 text-xs text-muted">
                <li v-for="slot in value.runs[i]?.sessions" :key="slot.starts_at" class="tabular-nums">
                  {{ format(slot) }}
                </li>
              </ul>
            </PortalDisclosure>
            <UCheckbox
              v-if="value.runs[i]?.editable"
              :model-value="edit.selected"
              :label="`Durchlauf ${i + 1} ändern`"
              :disabled="busy || !!review || !!transferError"
              @update:model-value="edit.selected = $event === true"
            />
            <p v-else-if="value.runs[i]" class="text-xs text-muted">
              {{ readOnlyReason(value.runs[i]!) }}
            </p>
            <div v-if="edit.selected && !review" class="grid gap-3 pt-1">
              <div class="grid gap-3 sm:grid-cols-2">
                <label class="grid gap-1 text-xs font-medium text-muted">
                  Ab Datum
                  <UInput
                    :model-value="edit.first_day"
                    type="date"
                    required
                    class="w-full"
                    @update:model-value="edit.first_day = String($event ?? '')"
                  />
                </label>
                <label class="grid gap-1 text-xs font-medium text-muted">
                  Unterrichtstage
                  <UInput
                    :model-value="edit.days"
                    type="number"
                    min="1"
                    max="60"
                    required
                    class="w-full"
                    @update:model-value="edit.days = String($event ?? '')"
                  />
                </label>
                <label class="grid gap-1 text-xs font-medium text-muted">
                  Beginn
                  <UInput
                    :model-value="edit.start"
                    type="time"
                    required
                    class="w-full"
                    @update:model-value="edit.start = String($event ?? '')"
                  />
                </label>
                <label class="grid gap-1 text-xs font-medium text-muted">
                  Ende
                  <UInput
                    :model-value="edit.end"
                    type="time"
                    required
                    class="w-full"
                    @update:model-value="edit.end = String($event ?? '')"
                  />
                </label>
              </div>
              <div class="grid gap-1.5">
                <span class="text-xs font-medium text-muted">Wochentage</span>
                <div class="flex flex-wrap gap-3">
                  <UCheckbox
                    v-for="(day, index) in ['Mo', 'Di', 'Mi', 'Do', 'Fr', 'Sa', 'So']"
                    :key="day"
                    :label="day"
                    :model-value="edit.weekdays.includes(index + 1)"
                    @update:model-value="
                      edit.weekdays =
                        $event === true
                          ? [...edit.weekdays, index + 1].sort()
                          : edit.weekdays.filter((d) => d !== index + 1)
                    "
                  />
                </div>
              </div>
              <label class="grid gap-1 text-xs font-medium text-muted">
                Ausnahmen (JJJJ-MM-TT, durch Komma getrennt)
                <UInput
                  :model-value="edit.excluded_dates"
                  maxlength="1000"
                  class="w-full"
                  @update:model-value="edit.excluded_dates = String($event ?? '')"
                />
              </label>
            </div>
            <div v-if="review && edit.selected" class="grid gap-1.5 rounded-lg bg-surface-muted/40 p-3">
              <p class="text-xs font-semibold">Neue Termine</p>
              <ul class="grid gap-1 text-xs tabular-nums">
                <li
                  v-for="slot in review.p_changes.find((change) => change.id === edit.id)?.sessions"
                  :key="slot.starts_at"
                >
                  {{ format(slot) }}
                </li>
              </ul>
            </div>
          </fieldset>
        </div>
        <UAlert
          v-if="invalid"
          color="error"
          variant="subtle"
          role="alert"
          description="Bitte Datum, Uhrzeiten, Unterrichtstage und Ausnahmen prüfen. Alle Termine müssen eindeutig und zukünftig sein."
        />
        <UAlert v-if="conflicts.length" color="error" variant="subtle" role="alert">
          <template #description>
            <ul class="grid gap-1 text-xs">
              <li v-for="(c, index) in conflicts" :key="index">
                Konflikt · Durchlauf
                {{ edits.findIndex((e) => e.id === review?.p_changes[c.run_no - 1]?.id) + 1 }}, Termin
                {{ c.session_no }} · {{ { class: 'Klasse', session: 'Termin', room: 'Raum' }[c.reason] }}
              </li>
            </ul>
          </template>
        </UAlert>
        <template v-if="transferError">
          <UAlert color="error" variant="subtle" role="alert" :description="transferError" />
          <div class="flex flex-wrap justify-end gap-2">
            <UButton type="button" color="neutral" variant="outline" @click="reload">Serie neu laden</UButton>
          </div>
        </template>
        <div v-else class="flex flex-wrap justify-end gap-2">
          <UButton
            v-if="review"
            type="button"
            color="neutral"
            variant="outline"
            :disabled="busy"
            @click="back"
          >
            Zurück zur Bearbeitung
          </UButton>
          <UButton
            type="submit"
            color="primary"
            variant="solid"
            :disabled="busy || !edits.some((edit) => edit.selected) || !!conflicts.length"
          >
            {{ review ? 'Serienänderungen speichern' : 'Terminänderungen prüfen' }}
          </UButton>
        </div>
      </form>
    </template>
  </UModal>
</template>
