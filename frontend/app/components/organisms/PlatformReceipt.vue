<script setup lang="ts">
import { computed, onBeforeUnmount, ref } from 'vue'
import { editableResultPlan, platformResources } from '../../../shared/platform/resources'
import type { PlatformPlan, PlatformPlanResult } from '../../../shared/platform/contracts'
import { actionLabels } from '~/lib/platform-transfer'
import { portalCardClass } from '~/lib/tones'
import JsonPreview from '~/components/atoms/JsonPreview.vue'
const props = defineProps<{ result: PlatformPlanResult; request: string; disabled?: boolean }>()
defineEmits<{ save: [value: unknown, name: string]; edit: [value: PlatformPlan] }>()
const editable = computed(() => editableResultPlan(props.result))
const labels = new Map(platformResources.map((res) => [res.kind, res.label[0]]))
const copiedKey = ref('')
let copyTimer: ReturnType<typeof setTimeout> | undefined
onBeforeUnmount(() => clearTimeout(copyTimer))

async function copyValue(key: string, value: string) {
  if (!value) return
  try {
    await navigator.clipboard.writeText(value)
    copiedKey.value = key
    clearTimeout(copyTimer)
    copyTimer = setTimeout(() => {
      if (copiedKey.value === key) copiedKey.value = ''
    }, 2000)
  } catch {
    copiedKey.value = ''
  }
}
</script>
<template>
  <UCard :class="portalCardClass({ accent: 'mint' })" :ui="{ body: 'grid min-w-0 gap-4 p-4 sm:p-5' }">
    <header class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-display font-semibold">{{ result.applied ? 'Übernahme bestätigt' : 'Vorschau' }}</h3>
      <UBadge :color="result.applied ? 'success' : 'neutral'" :variant="result.applied ? 'subtle' : 'soft'"
        >{{ result.results.length }} {{ result.results.length === 1 ? 'Schritt' : 'Schritte' }}</UBadge
      >
    </header>
    <div class="flex flex-wrap items-center gap-1.5 text-xs break-all text-muted-foreground">
      <span>Import-ID <code>{{ request }}</code></span>
      <UButton
        type="button"
        size="sm"
        square
        color="neutral"
        variant="ghost"
        class="min-h-0 size-9 rounded-full"
        :icon="copiedKey === 'req' ? 'i-lucide-check' : 'i-lucide-copy'"
        aria-label="Import-ID kopieren"
        @click="copyValue('req', request)"
      />
    </div>
    <ol class="grid min-w-0 gap-3">
      <li
        v-for="(row, index) in result.results"
        :key="row.key"
        class="grid min-w-0 gap-2 border-t border-hairline pt-3"
      >
        <div class="flex min-w-0 flex-wrap items-center gap-2 text-sm">
          <span class="font-medium">{{ index + 1 }}. {{ labels.get(row.kind) ?? row.kind }}</span
          ><UBadge
            :color="row.action === 'delete' ? 'error' : 'neutral'"
            :variant="row.action === 'delete' ? 'subtle' : 'outline'"
            >{{ actionLabels[row.action] }}</UBadge
          ><code class="break-all text-muted-foreground">{{ row.key }}</code>
        </div>
        <div
          v-if="row.id"
          class="flex flex-wrap items-center gap-1.5 font-mono text-xs break-all text-muted-foreground"
        >
          <span>{{ row.id }}</span>
          <UButton
            type="button"
            size="sm"
            square
            color="neutral"
            variant="ghost"
            class="min-h-0 size-9 rounded-full"
            :icon="copiedKey === 'id:' + row.key ? 'i-lucide-check' : 'i-lucide-copy'"
            aria-label="Datensatz-ID kopieren"
            @click="copyValue('id:' + row.key, row.id)"
          />
        </div>
        <div v-if="row.values" class="grid min-w-0 gap-1.5">
          <UButton
            type="button"
            size="sm"
            color="neutral"
            variant="ghost"
            class="justify-self-start rounded-full"
            :icon="copiedKey === 'val:' + row.key ? 'i-lucide-check' : 'i-lucide-copy'"
            @click="copyValue('val:' + row.key, JSON.stringify(row.values, null, 2))"
          >
            {{ copiedKey === 'val:' + row.key ? 'Kopiert' : 'JSON kopieren' }}
          </UButton>
          <JsonPreview :value="row.values" :label="'Daten für ' + row.key" />
        </div>
      </li>
    </ol>
    <div class="flex flex-wrap gap-2">
      <UButton
        color="neutral"
        variant="outline"
        class="rounded-full"
        icon="i-lucide-download"
        :disabled="disabled"
        @click="$emit('save', result, 'ergebnis')"
        >Ergebnis als JSON</UButton
      >
      <template v-if="editable">
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="disabled"
          @click="$emit('save', editable, 'bearbeiten')"
          >Bearbeitbaren Plan exportieren</UButton
        >
        <UButton
          color="neutral"
          variant="soft"
          class="rounded-full"
          icon="i-lucide-file-pen-line"
          :disabled="disabled"
          @click="$emit('edit', editable)"
          >Werte bearbeiten</UButton
        >
      </template>
    </div>
    <slot />
  </UCard>
</template>
