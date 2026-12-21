<script setup lang="ts">
import type { Draft } from '~/lib/course-creator'
import Button from '~/components/ui/Button.vue'

defineProps<{
  entries: Draft[]
  busy: boolean
}>()

const discard = defineModel<string>('discard', { required: true })

defineEmits<{
  start: []
  openCourse: [runId: string]
  continue: [draftId: string]
  duplicate: [row: Draft]
  discardConfirm: [row: Draft]
}>()
</script>

<template>
  <div class="grid gap-4 text-sm">
    <Button :disabled="busy" @click="$emit('start')">Neuen Kurs erstellen</Button>
    <p v-if="!entries.length" class="text-muted-foreground">Keine gespeicherten Entwürfe.</p>
    <article v-for="row in entries" :key="row.id" class="grid gap-2 border-t pt-3">
      <h3 class="wrap-anywhere font-semibold">{{ row.title || 'Ohne Titel' }}</h3>
      <p class="text-muted-foreground">
        {{ row.from_enquiry ? 'Anfrage · ' : '' }}{{ new Date(row.updated_at).toLocaleString('de-DE') }}
      </p>
      <div class="flex flex-wrap gap-2">
        <Button
          v-if="row.course_run_id"
          size="sm"
          :disabled="busy"
          @click="$emit('openCourse', row.course_run_id)"
          >Kurs öffnen</Button
        >
        <template v-else-if="row.state === 'editing'">
          <Button size="sm" :disabled="busy" @click="$emit('continue', row.id)">Fortsetzen</Button>
          <Button
            v-if="!row.from_enquiry"
            size="sm"
            variant="outline"
            :disabled="busy"
            @click="$emit('duplicate', row)"
            >Duplizieren</Button
          >
          <Button size="sm" variant="ghost" :disabled="busy" @click="discard = row.id">Verwerfen</Button>
        </template>
      </div>
      <div v-if="discard === row.id" class="grid gap-2">
        <p>Diesen Entwurf dauerhaft verwerfen?</p>
        <Button variant="destructive" :disabled="busy" @click="$emit('discardConfirm', row)"
          >Endgültig verwerfen</Button
        >
        <Button variant="outline" :disabled="busy" @click="discard = ''">Abbrechen</Button>
      </div>
    </article>
  </div>
</template>
