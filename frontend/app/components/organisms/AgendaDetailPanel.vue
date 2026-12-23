<script setup lang="ts">
import type { Appointment } from '~/lib/agenda'
import DetailInspector from '~/components/organisms/DetailInspector.vue'
import Button from '~/components/ui/Button.vue'
import Badge from '~/components/ui/Badge.vue'

defineProps<{
  selected?: Appointment
  rangeLabel: string
  meeting?: string
  compact?: boolean
}>()

const emit = defineEmits<{
  close: []
  saveEvent: []
  edit: [item: Appointment]
}>()
</script>
<template>
  <DetailInspector
    :open="!!selected"
    :title="selected?.title ?? 'Termin'"
    @update:open="!$event && emit('close')"
  >
    <template #metadata
      ><Badge>{{
        selected?.job ? 'Auftrag' : selected?.run ? 'Kurs' : selected?.published ? 'Veranstaltung' : 'Privat'
      }}</Badge></template
    >
    <div v-if="selected" class="grid gap-3 text-sm">
      <p>{{ rangeLabel }}</p>
      <p v-if="selected.description" class="whitespace-pre-line wrap-anywhere">{{ selected.description }}</p>
      <p v-if="selected.context" class="text-muted-foreground wrap-anywhere">{{ selected.context }}</p>
      <p v-if="selected.topics?.length" class="text-muted-foreground wrap-anywhere">
        {{ selected.topics.join(' · ') }}
      </p>
      <Button v-if="selected.event?.link_url" as-child variant="outline"
        ><a :href="selected.event.link_url" target="_blank" rel="noopener noreferrer"
          >Veranstaltungslink öffnen</a
        ></Button
      >
      <Button v-if="selected.event" variant="outline" @click="emit('saveEvent')"
        >Als ICS herunterladen</Button
      >
      <Button v-if="meeting" as-child variant="outline"
        ><a :href="meeting" target="_blank" rel="noopener noreferrer">Besprechung öffnen</a></Button
      >
      <Button v-if="!compact && selected.personal?.version" variant="outline" @click="emit('edit', selected)"
        >Termin bearbeiten</Button
      >
      <Button v-if="selected.job" as-child
        ><NuxtLink :to="{ path: '/jobs', query: { job: selected.job } }">Auftrag öffnen</NuxtLink></Button
      >
      <Button v-if="selected.run" as-child :variant="selected.job ? 'outline' : 'default'"
        ><NuxtLink :to="{ path: '/courses', query: { run: selected.run, view: 'course' } }"
          >Zum Kurs</NuxtLink
        ></Button
      >
    </div>
  </DetailInspector>
</template>
