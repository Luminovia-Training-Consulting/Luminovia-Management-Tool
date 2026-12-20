<script setup lang="ts">
import { computed } from 'vue'
import { ArrowUpRight, CalendarCheck } from 'lucide-vue-next'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import type { Appointment } from '~/lib/agenda'
const props = defineProps<{ items: Appointment[] }>()
defineEmits<{ select: [Appointment] }>()
const day = new Intl.DateTimeFormat('de-DE', { dateStyle: 'full' })
const time = new Intl.DateTimeFormat('de-DE', { timeStyle: 'short' })
const groups = computed(() => Object.groupBy(props.items, (x) => day.format(new Date(x.start))))
</script>
<template>
  <div class="grid gap-5">
    <section v-for="(rows, date) in groups" :key="date" class="grid gap-2">
      <h3 class="text-sm font-semibold text-muted-foreground">{{ date }}</h3>
      <Card class="divide-y p-0">
        <Button
          v-for="item in rows"
          :key="item.id"
          variant="ghost"
          class="h-auto w-full justify-start gap-3 px-4 py-4 text-left"
          @click="$emit('select', item)"
        >
          <CalendarCheck aria-hidden="true" class="shrink-0 text-calendar" />
          <time class="shrink-0 text-xs" :datetime="item.start">{{ time.format(new Date(item.start)) }}</time>
          <span class="min-w-0 grow border-l-2 border-calendar pl-3 wrap-anywhere">{{ item.title }}</span>
          <ArrowUpRight aria-hidden="true" class="shrink-0 text-muted-foreground" /> </Button
      ></Card>
    </section>
  </div>
</template>
