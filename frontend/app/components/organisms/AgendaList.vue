<script setup lang="ts">
import { computed } from 'vue'
import AgendaSummary from '~/components/molecules/AgendaSummary.vue'
import type { Appointment } from '~/lib/agenda'
import { tone, tones, type Palette } from '~/lib/agenda-display'
import { getDateTimeFormatter } from '~/lib/format-cache'
const props = defineProps<{
  items: Appointment[]
  zone?: string
  palette?: Palette
  compact?: boolean
  canOpenOrders?: boolean
}>()
defineEmits<{ select: [Appointment] }>()
const endDate = computed(() =>
  getDateTimeFormatter('de-DE', { day: 'numeric', month: 'short', timeZone: props.zone }),
)
const time = computed(() => getDateTimeFormatter('de-DE', { timeStyle: 'short', timeZone: props.zone }))
const day = computed(() => getDateTimeFormatter('de-DE', { dateStyle: 'full', timeZone: props.zone }))
const groups = computed(() => Object.groupBy(props.items, (x) => day.value.format(new Date(x.start))))
function colours(item: Appointment) {
  return tones[tone(item, props.palette)]
}
</script>
<template>
  <div class="grid gap-5">
    <section v-for="(rows, date) in groups" :key="date" class="grid gap-2">
      <h3
        class="flex items-center gap-2 text-xs font-semibold tracking-wider text-muted-foreground uppercase"
      >
        <span class="size-2 rounded-full bg-calendar" aria-hidden="true" />{{ date }}
      </h3>
      <div class="grid gap-2">
        <div
          v-for="item in rows"
          :key="(item.job ? 'job-' : '') + item.id"
          class="flex items-center overflow-hidden rounded-2xl border border-hairline bg-card shadow-xs transition-colors hover:border-calendar/50"
        >
          <span class="w-1.5 self-stretch" :class="colours(item).dot" aria-hidden="true" />
          <div class="flex min-w-0 flex-1 flex-wrap items-center">
            <template v-if="item.run">
              <UButton
                :to="{ path: '/courses', query: { run: item.run, view: 'course' } }"
                color="neutral"
                variant="ghost"
                class="h-auto min-w-0 flex-1 justify-start gap-3 rounded-none px-4 py-3.5 text-left font-normal whitespace-normal"
              >
                <AgendaSummary
                  :item="item"
                  :accent="colours(item).border"
                  :time="time"
                  :end-date="endDate"
                  :course="!item.job"
                />
              </UButton>
              <UButton
                v-if="item.job && canOpenOrders"
                :to="{ path: '/orders', query: { job: item.job } }"
                color="neutral"
                variant="outline"
                size="sm"
                class="mr-2 mb-2 ml-4 shrink-0 rounded-full sm:mb-0 sm:ml-0"
              >
                Auftrag öffnen
              </UButton>
              <UButton
                v-if="!compact"
                type="button"
                color="neutral"
                variant="ghost"
                size="sm"
                square
                icon="i-lucide-chevron-down"
                :ui="{ leadingIcon: 'text-muted-foreground' }"
                class="mr-2 min-h-0 size-9 shrink-0 rounded-full"
                aria-label="Details einblenden"
                @click="$emit('select', item)"
              />
            </template>
            <template v-else>
              <UButton
                type="button"
                color="neutral"
                variant="ghost"
                class="h-auto min-w-0 flex-1 justify-start gap-3 rounded-none px-4 py-3.5 text-left font-normal whitespace-normal"
                @click="$emit('select', item)"
              >
                <AgendaSummary :item="item" :accent="colours(item).border" :time="time" :end-date="endDate" />
              </UButton>
              <UButton
                v-if="item.job && canOpenOrders"
                :to="{ path: '/orders', query: { job: item.job } }"
                color="neutral"
                variant="outline"
                size="sm"
                class="mr-3 mb-2 ml-4 shrink-0 rounded-full sm:mb-0 sm:ml-0"
              >
                Auftrag öffnen
              </UButton>
            </template>
          </div>
        </div>
      </div>
    </section>
  </div>
</template>
