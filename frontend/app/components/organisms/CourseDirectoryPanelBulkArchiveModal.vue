<script setup lang="ts">
import type { CourseSummary } from '~/lib/course-library'

defineProps<{
  mode?: 'archive' | 'restore'
  rows: readonly CourseSummary[]
  busy: boolean
}>()

const emit = defineEmits<{
  close: []
  confirm: []
}>()
</script>

<template>
  <UModal
    :open="!!mode"
    :title="mode === 'archive' ? 'Kurse archivieren' : 'Kurse wiederherstellen'"
    :description="
      mode === 'archive'
        ? `${rows.length} aktive Durchführungen werden archiviert.`
        : `${rows.length} archivierte Durchführungen werden wiederhergestellt.`
    "
    :dismissible="!busy"
    :ui="{
      content: 'max-h-[92dvh] w-[min(32rem,calc(100%-2rem))] max-w-none',
      body: 'min-h-0 flex-1 overflow-y-auto p-5',
    }"
    @update:open="!$event && !busy && emit('close')"
  >
    <template #body>
      <div v-if="mode" class="grid gap-3 text-sm">
        <UAlert
          color="warning"
          variant="subtle"
          :description="
            mode === 'archive'
              ? 'Offene oder besetzte Aufträge können die Archivierung verhindern. Der Veröffentlichungsstatus bleibt erhalten.'
              : 'Veröffentlichte Kurse werden wieder sichtbar.'
          "
        />
        <ul
          class="max-h-48 space-y-1 overflow-y-auto rounded-lg border border-hairline bg-surface-muted/40 p-3 text-xs"
        >
          <li v-for="row in rows.slice(0, 10)" :key="row.id" class="truncate">
            {{ row.course_template_summary?.title || row.jobs[0]?.title || 'Kurs' }}
          </li>
        </ul>
      </div>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton color="neutral" variant="outline" :disabled="busy" @click="emit('close')">Abbrechen</UButton>
        <UButton color="primary" variant="solid" :disabled="busy" @click="emit('confirm')">
          {{ mode === 'archive' ? 'Archivieren bestätigen' : 'Wiederherstellen bestätigen' }}
        </UButton>
      </div>
    </template>
  </UModal>
</template>
