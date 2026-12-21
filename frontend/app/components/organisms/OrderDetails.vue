<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import { RouterLink } from 'vue-router'
import { money } from '~/lib/finance'
import { Download, FileText } from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'
import Badge from '~/components/ui/Badge.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import type { Allocation, OrderFile } from '~/lib/orders'

defineProps<{
  allocation: Allocation
  files: OrderFile[] | undefined
  fileError: boolean
  pending: string
  failed: string
}>()
defineEmits<{ download: [file: OrderFile]; retry: [] }>()
const date = new Intl.DateTimeFormat('de-DE', { dateStyle: 'medium', timeStyle: 'short' })
</script>

<template>
  <div class="space-y-2">
    <div v-if="allocation.currency && allocation.total_amount !== undefined">
      <p class="text-xs text-muted-foreground">Vereinbartes Gesamthonorar</p>
      <p class="text-lg font-semibold">{{ money(allocation.total_amount, allocation.currency) }}</p>
    </div>
    <Badge variant="success">Bestätigt</Badge>
    <p class="text-sm text-muted-foreground">
      Angenommen am {{ date.format(new Date(allocation.created_at)) }}
    </p>
    <RouterLink
      :to="{ path: '/finance', query: { claim: allocation.id } }"
      class="block text-sm text-primary underline"
      >Honorar und Abrechnung</RouterLink
    >
  </div>
  <section class="space-y-2">
    <h3 class="font-semibold">Auftragstermine</h3>
    <p class="text-xs text-muted-foreground">Ortszeit · {{ date.resolvedOptions().timeZone }}</p>
    <ol class="border-s ps-4">
      <li
        v-for="slot in allocation.assignment_sessions"
        :key="slot.id"
        class="list-disc py-2 text-sm marker:text-primary"
      >
        {{ date.formatRange(new Date(slot.starts_at), new Date(slot.ends_at)) }}
      </li>
    </ol>
  </section>
  <section class="space-y-2">
    <h3 class="font-semibold">Auftragsdateien</h3>
    <AsyncState
      v-if="fileError"
      state="unavailable"
      message="Dateien konnten nicht geladen werden."
      @retry="$emit('retry')"
    />
    <AsyncState v-else-if="!files" state="loading" />
    <p v-else-if="!files.length" class="text-sm text-muted-foreground">Keine Dateien freigegeben.</p>
    <ul v-else class="divide-y">
      <li v-for="file in files" :key="file.id" class="py-2">
        <div class="flex items-center gap-2">
          <FileText aria-hidden="true" class="size-4 shrink-0 text-muted-foreground" />
          <div class="min-w-0 flex-1 text-sm wrap-anywhere">
            {{ file.original_name }}
            <p class="text-xs text-muted-foreground">
              {{ file.scope === 'job_after' ? 'Nach Auftragsannahme' : 'Vor Auftragsannahme' }}
            </p>
          </div>
          <Button
            v-if="file.status === 'clean' && file.current_version_id"
            size="icon"
            variant="outline"
            :disabled="!!pending"
            :aria-label="file.original_name + ' herunterladen'"
            @click="$emit('download', file)"
          >
            <Download aria-hidden="true" />
          </Button>
          <span v-else class="text-xs text-muted-foreground">Nicht verfügbar</span>
        </div>
        <div v-if="failed === file.id" role="alert" class="text-sm text-danger">
          Download fehlgeschlagen. <Button variant="link" @click="$emit('retry')">Auftrag neu laden</Button>
        </div>
      </li>
    </ul>
  </section>
  <Disclosure v-if="allocation.terms" trigger-class="text-sm font-medium">
    <template #summary>Bedingungen · Version {{ allocation.terms_version }}</template>
    <p class="mt-2 text-sm whitespace-pre-wrap wrap-anywhere">{{ allocation.terms }}</p>
  </Disclosure>
</template>
