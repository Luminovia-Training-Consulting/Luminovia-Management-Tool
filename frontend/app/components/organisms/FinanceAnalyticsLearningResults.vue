<script setup lang="ts">
import type { LearningAnalyticsReport } from '~/lib/finance-report-schema'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'

defineProps<{
  report: LearningAnalyticsReport
  page: number
}>()

const emit = defineEmits<{ page: [next: number] }>()

const statusLabels = {
  all: 'Alle Kurse',
  draft: 'Entwurf',
  running: 'Laufend',
  upcoming: 'Anstehend',
  finished: 'Abgeschlossen',
  archived: 'Archiviert',
}
</script>
<template>
  <p class="text-sm text-muted-foreground tabular-nums">
    {{ report.time_zone }} · {{ report.totals.courses }} Kurse · {{ report.totals.participants }} Personen ·
    {{ report.totals.completions }} Abschlüsse · {{ report.totals.certificates }} Zertifikate
  </p>
  <AsyncState v-if="!report.courses.length" state="empty" />
  <Card
    v-for="course in report.courses"
    :key="course.id"
    accent="pink"
    class="space-y-1 rounded-2xl wrap-anywhere"
  >
    <p class="text-sm text-muted-foreground">{{ course.organisation }} · {{ statusLabels[course.status] }}</p>
    <h3 class="font-display font-semibold tracking-tight">{{ course.title }}</h3>
    <p class="tabular-nums">
      {{ course.enrolments }} Anmeldungen · {{ course.completions }} Abschlüsse ·
      {{ course.certificates }} Zertifikate
    </p>
    <p class="text-sm text-muted-foreground tabular-nums">
      {{ course.sessions }} Termine · {{ course.minutes }} Minuten · {{ course.present }} anwesend ·
      {{ course.excused }} entschuldigt · {{ course.absent }} abwesend
    </p>
  </Card>
  <div v-if="page > 1 || page * 25 < report.totals.courses" class="flex flex-wrap items-center gap-3">
    <Button variant="tinted" shape="pill" :disabled="page === 1" @click="emit('page', page - 1)"
      >Zurück</Button
    >
    <span class="text-sm text-muted-foreground tabular-nums">Seite {{ page }}</span>
    <Button
      variant="tinted"
      shape="pill"
      :disabled="page * 25 >= report.totals.courses"
      @click="emit('page', page + 1)"
      >Weiter</Button
    >
  </div>
</template>
