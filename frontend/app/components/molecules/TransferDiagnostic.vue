<script setup lang="ts">
import type { ExchangeDiagnostic } from '~/lib/exchange-errors'
import { AlertCircle } from 'lucide-vue-next'
defineProps<{ issue: ExchangeDiagnostic; request?: string }>()
</script>
<template>
  <div
    role="alert"
    class="flex min-w-0 items-start gap-2 rounded-lg border border-danger/30 bg-danger/5 p-3 text-sm text-danger"
  >
    <AlertCircle aria-hidden="true" class="mt-0.5 size-4 shrink-0" />
    <div class="min-w-0 space-y-1 break-words">
      <p>{{ issue.message }}</p>
      <div class="flex flex-wrap gap-x-3 gap-y-1 break-all font-mono text-xs">
        <span>{{ issue.code }}</span>
        <span v-if="issue.status">HTTP {{ issue.status }}</span>
        <span v-if="issue.path">{{ issue.path }}</span>
        <span v-if="issue.material">Anhang {{ issue.material }}</span>
        <span v-if="request">Import-ID {{ request }}</span>
      </div>
    </div>
  </div>
</template>
