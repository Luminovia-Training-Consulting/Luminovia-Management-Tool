<script setup lang="ts">
import { Check, Copy, Download, FilePenLine } from 'lucide-vue-next'
import { computed, onBeforeUnmount, ref } from 'vue'
import { editableResultPlan, platformResources } from '../../../shared/platform/resources'
import type { PlatformPlan, PlatformPlanResult } from '../../../shared/platform/contracts'
import { actionLabels } from '~/lib/platform-transfer'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Badge from '~/components/ui/Badge.vue'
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
  <Card accent="mint" class="grid min-w-0 gap-4 rounded-2xl p-4 sm:p-5">
    <header class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-display font-semibold">{{ result.applied ? 'Übernahme bestätigt' : 'Vorschau' }}</h3>
      <Badge :variant="result.applied ? 'success' : 'secondary'"
        >{{ result.results.length }} {{ result.results.length === 1 ? 'Schritt' : 'Schritte' }}</Badge
      >
    </header>
    <div class="flex flex-wrap items-center gap-1.5 text-xs break-all text-muted-foreground">
      <span
        >Import-ID <code>{{ request }}</code></span
      >
      <Button
        type="button"
        size="icon-sm"
        variant="ghost"
        shape="pill"
        aria-label="Import-ID kopieren"
        @click="copyValue('req', request)"
      >
        <Check v-if="copiedKey === 'req'" class="size-3.5" aria-hidden="true" />
        <Copy v-else class="size-3.5" aria-hidden="true" />
      </Button>
    </div>
    <ol class="grid min-w-0 gap-3">
      <li
        v-for="(row, index) in result.results"
        :key="row.key"
        class="grid min-w-0 gap-2 border-t border-hairline pt-3"
      >
        <div class="flex min-w-0 flex-wrap items-center gap-2 text-sm">
          <span class="font-medium">{{ index + 1 }}. {{ labels.get(row.kind) ?? row.kind }}</span
          ><Badge :variant="row.action === 'delete' ? 'destructive' : 'outline'">{{
            actionLabels[row.action]
          }}</Badge
          ><code class="break-all text-muted-foreground">{{ row.key }}</code>
        </div>
        <div
          v-if="row.id"
          class="flex flex-wrap items-center gap-1.5 font-mono text-xs break-all text-muted-foreground"
        >
          <span>{{ row.id }}</span>
          <Button
            type="button"
            size="icon-sm"
            variant="ghost"
            shape="pill"
            aria-label="Datensatz-ID kopieren"
            @click="copyValue('id:' + row.key, row.id)"
          >
            <Check v-if="copiedKey === 'id:' + row.key" class="size-3.5" aria-hidden="true" />
            <Copy v-else class="size-3.5" aria-hidden="true" />
          </Button>
        </div>
        <div v-if="row.values" class="grid min-w-0 gap-1.5">
          <Button
            type="button"
            size="sm"
            variant="ghost"
            shape="pill"
            class="justify-self-start"
            @click="copyValue('val:' + row.key, JSON.stringify(row.values, null, 2))"
          >
            <Check v-if="copiedKey === 'val:' + row.key" class="size-3.5" aria-hidden="true" />
            <Copy v-else class="size-3.5" aria-hidden="true" />
            {{ copiedKey === 'val:' + row.key ? 'Kopiert' : 'JSON kopieren' }}
          </Button>
          <JsonPreview :value="row.values" :label="'Daten für ' + row.key" />
        </div>
      </li>
    </ol>
    <div class="flex flex-wrap gap-2">
      <Button variant="outline" shape="pill" :disabled="disabled" @click="$emit('save', result, 'ergebnis')"
        ><Download aria-hidden="true" />Ergebnis als JSON</Button
      >
      <template v-if="editable">
        <Button
          variant="outline"
          shape="pill"
          :disabled="disabled"
          @click="$emit('save', editable, 'bearbeiten')"
          >Bearbeitbaren Plan exportieren</Button
        >
        <Button variant="secondary" shape="pill" :disabled="disabled" @click="$emit('edit', editable)"
          ><FilePenLine aria-hidden="true" />Werte bearbeiten</Button
        >
      </template>
    </div>
    <slot />
  </Card>
</template>
