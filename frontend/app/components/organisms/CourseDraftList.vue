<script setup lang="ts">
import type { Draft } from '~/lib/course-creator'
import Alert from '~/components/ui/Alert.vue'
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
    <Button shape="pill" :disabled="busy" @click="$emit('start')">Neuen Kurs erstellen</Button>
    <p v-if="!entries.length" class="text-muted-foreground">Keine gespeicherten Entwürfe.</p>
    <article v-for="row in entries" :key="row.id" class="grid gap-2 border-t border-hairline/80 pt-3">
      <h3 class="wrap-anywhere font-semibold">{{ row.title || 'Ohne Titel' }}</h3>
      <p class="text-xs text-muted-foreground tabular-nums">
        {{ row.from_enquiry ? 'Anfrage · ' : '' }}{{ new Date(row.updated_at).toLocaleString('de-DE') }}
      </p>
      <div class="flex flex-wrap gap-2">
        <Button
          v-if="row.course_run_id"
          size="sm"
          shape="pill"
          :disabled="busy"
          @click="$emit('openCourse', row.course_run_id)"
          >Kurs öffnen</Button
        >
        <template v-else-if="row.state === 'editing'">
          <Button size="sm" shape="pill" :disabled="busy" @click="$emit('continue', row.id)"
            >Fortsetzen</Button
          >
          <Button
            v-if="!row.from_enquiry"
            size="sm"
            variant="outline"
            shape="pill"
            :disabled="busy"
            @click="$emit('duplicate', row)"
            >Duplizieren</Button
          >
          <Button size="sm" variant="ghost" shape="pill" :disabled="busy" @click="discard = row.id"
            >Verwerfen</Button
          >
        </template>
      </div>
      <Alert v-if="discard === row.id" tone="destructive" class="grid gap-2">
        <p>Diesen Entwurf dauerhaft verwerfen?</p>
        <div class="flex flex-wrap gap-2">
          <Button
            size="sm"
            variant="destructive"
            shape="pill"
            :disabled="busy"
            @click="$emit('discardConfirm', row)"
            >Endgültig verwerfen</Button
          >
          <Button size="sm" variant="outline" shape="pill" :disabled="busy" @click="discard = ''"
            >Abbrechen</Button
          >
        </div>
      </Alert>
    </article>
  </div>
</template>
