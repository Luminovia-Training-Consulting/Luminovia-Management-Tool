<script setup lang="ts">
import { computed } from 'vue'
import { ChevronDown } from 'lucide-vue-next'
import AgendaSummary from '~/components/molecules/AgendaSummary.vue'
import Button from '~/components/ui/Button.vue'
import type { Appointment } from '~/lib/agenda'
import { tone, tones, type Palette } from '~/lib/agenda-display'
import { getDateTimeFormatter } from '~/lib/format-cache'
const props = defineProps<{ items: Appointment[]; zone?: string; palette?: Palette; compact?: boolean }>()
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
          <template v-if="item.run && !item.job">
            <Button
              as-child
              variant="ghost"
              class="h-auto min-w-0 flex-1 justify-start gap-3 rounded-none px-4 py-3.5 text-left whitespace-normal"
            >
              <NuxtLink :to="{ path: '/courses', query: { run: item.run, view: 'course' } }">
                <AgendaSummary
                  :item="item"
                  :accent="colours(item).border"
                  :time="time"
                  :end-date="endDate"
                  course
                />
              </NuxtLink>
            </Button>
            <Button
              v-if="!compact"
              type="button"
              variant="ghost"
              size="icon-sm"
              shape="pill"
              class="mr-2 shrink-0"
              aria-label="Details einblenden"
              @click="$emit('select', item)"
            >
              <ChevronDown class="size-4 text-muted-foreground" aria-hidden="true" />
            </Button>
          </template>
          <Button
            v-else
            variant="ghost"
            class="h-auto min-w-0 flex-1 justify-start gap-3 rounded-none px-4 py-3.5 text-left whitespace-normal"
            @click="$emit('select', item)"
          >
            <AgendaSummary :item="item" :accent="colours(item).border" :time="time" :end-date="endDate" />
          </Button>
          <Button v-if="item.job && item.run" as-child variant="outline" size="sm" class="mr-3 rounded-full">
            <NuxtLink :to="{ path: '/courses', query: { run: item.run, view: 'course' } }"
              >Kurs öffnen</NuxtLink
            >
          </Button>
        </div>
      </div>
    </section>
  </div>
</template>
