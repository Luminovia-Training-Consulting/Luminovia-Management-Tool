<script setup lang="ts">
import { computed } from 'vue'
import AgendaSummary from '~/components/molecules/AgendaSummary.vue'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import type { Appointment } from '~/lib/agenda'
import { accent, type Palette } from '~/lib/agenda-display'
const props = defineProps<{ items: Appointment[]; zone?: string; palette?: Palette }>()
defineEmits<{ select: [Appointment] }>()
const endDate = computed(
  () => new Intl.DateTimeFormat('de-DE', { day: 'numeric', month: 'short', timeZone: props.zone }),
)
const time = computed(() => new Intl.DateTimeFormat('de-DE', { timeStyle: 'short', timeZone: props.zone }))
const day = computed(() => new Intl.DateTimeFormat('de-DE', { dateStyle: 'full', timeZone: props.zone }))
const groups = computed(() => Object.groupBy(props.items, (x) => day.value.format(new Date(x.start))))
</script>
<template>
  <div class="grid gap-5">
    <section v-for="(rows, date) in groups" :key="date" class="grid gap-2">
      <h3 class="text-sm font-semibold text-muted-foreground">{{ date }}</h3>
      <Card class="gap-0 divide-y overflow-hidden p-0">
        <div v-for="item in rows" :key="(item.job ? 'job-' : '') + item.id" class="flex items-center">
          <Button
            v-if="item.run && !item.job"
            as-child
            variant="ghost"
            class="h-auto w-full min-w-0 justify-start gap-3 px-4 py-4 text-left whitespace-normal"
          >
            <NuxtLink :to="{ path: '/courses', query: { run: item.run, view: 'course' } }">
              <AgendaSummary
                :item="item"
                :accent="accent(item, palette)"
                :time="time"
                :end-date="endDate"
                course
              />
            </NuxtLink>
          </Button>
          <Button
            v-else
            variant="ghost"
            class="h-auto min-w-0 flex-1 justify-start gap-3 px-4 py-4 text-left whitespace-normal"
            @click="$emit('select', item)"
          >
            <AgendaSummary :item="item" :accent="accent(item, palette)" :time="time" :end-date="endDate" />
          </Button>
          <Button v-if="item.job && item.run" as-child variant="outline" size="sm" class="mr-2">
            <NuxtLink :to="{ path: '/courses', query: { run: item.run, view: 'course' } }"
              >Kurs öffnen</NuxtLink
            >
          </Button>
        </div></Card
      >
    </section>
  </div>
</template>
