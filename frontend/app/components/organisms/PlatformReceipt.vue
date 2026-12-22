<script setup lang="ts">
import { computed } from 'vue'
import { Download, FilePenLine } from 'lucide-vue-next'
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
</script>
<template>
  <Card accent="mint" class="grid min-w-0 gap-4 rounded-2xl p-4 sm:p-5">
    <header class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-display font-semibold">{{ result.applied ? 'Übernahme bestätigt' : 'Vorschau' }}</h3>
      <Badge :variant="result.applied ? 'success' : 'secondary'"
        >{{ result.results.length }} {{ result.results.length === 1 ? 'Schritt' : 'Schritte' }}</Badge
      >
    </header>
    <p class="text-xs break-all text-muted-foreground">
      Import-ID <code>{{ request }}</code>
    </p>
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
        <p v-if="row.id" class="font-mono text-xs break-all text-muted-foreground">{{ row.id }}</p>
        <JsonPreview v-if="row.values" :value="row.values" :label="'Daten für ' + row.key" />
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
