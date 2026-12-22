<script setup lang="ts">
import { BriefcaseBusiness, CalendarDays, ClipboardCheck } from 'lucide-vue-next'
import MetricLink from '~/components/atoms/MetricLink.vue'
import type { Dashboard } from '~/lib/dashboard'
defineProps<{ summary: Dashboard; company: boolean }>()
</script>
<template>
  <section class="grid min-w-0 grid-cols-3 gap-2 sm:gap-3" aria-label="Kennzahlen">
    <MetricLink
      :icon="BriefcaseBusiness"
      :short-label="company ? 'Offen' : 'Stellen'"
      :to="company ? '/courses' : '/jobs'"
      :label="company ? 'Offene Ausschreibungen und Anfragen' : 'Offene Stellen'"
      :value="summary.open_count"
    />
    <MetricLink
      tone="success"
      :icon="ClipboardCheck"
      :short-label="company ? 'Besetzt' : 'Einsätze'"
      :to="company ? '/courses' : '/orders'"
      :label="company ? 'Besetzte Aufträge' : 'Bestätigte Einsätze'"
      :value="summary.assignment_count"
    />
    <MetricLink
      tone="calendar"
      :icon="CalendarDays"
      short-label="Termine"
      :to="company ? { path: '/calendar', query: { scope: 'courses' } } : '/calendar'"
      label="Anstehende Termine"
      :value="summary.next_session_count"
    />
  </section>
</template>
