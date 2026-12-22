<script setup lang="ts">
import { BriefcaseBusiness, CalendarDays, ClipboardCheck, GraduationCap } from 'lucide-vue-next'
import MetricLink from '~/components/atoms/MetricLink.vue'
import type { Dashboard } from '~/lib/dashboard'
defineProps<{ summary: Dashboard; company: boolean }>()
</script>
<template>
  <section class="grid min-w-0 grid-cols-2 gap-3 sm:grid-cols-3" aria-label="Kennzahlen">
    <MetricLink
      tone="mint"
      :icon="BriefcaseBusiness"
      short-label="Offene Stellen"
      :to="company ? '/courses' : '/jobs'"
      :label="company ? 'Offene Ausschreibungen und Anfragen' : 'Offene Stellen'"
      :value="summary.open_count"
    />
    <MetricLink
      tone="peach"
      :icon="company ? ClipboardCheck : GraduationCap"
      :short-label="company ? 'Besetzt' : 'Meine Aufträge'"
      :to="company ? '/courses' : '/orders'"
      :label="company ? 'Besetzte Aufträge' : 'Bestätigte Einsätze'"
      :value="summary.assignment_count"
    />
    <MetricLink
      tone="yellow"
      wide
      :icon="CalendarDays"
      short-label="Deine nächsten Termine"
      class="col-span-2 sm:col-span-1"
      :to="company ? { path: '/calendar', query: { scope: 'courses' } } : '/calendar'"
      label="Anstehende Termine"
      :value="summary.next_session_count"
    />
  </section>
</template>
