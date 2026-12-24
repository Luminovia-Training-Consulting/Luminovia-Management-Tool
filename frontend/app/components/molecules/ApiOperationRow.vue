<script setup lang="ts">
import { computed, ref } from 'vue'
import EmptyHint from '~/components/atoms/EmptyHint.vue'
import JsonPreview from '~/components/atoms/JsonPreview.vue'
import KeyValue from '~/components/atoms/KeyValue.vue'
import Badge from '~/components/ui/Badge.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import type { ApiHttpMethod, ApiOperation } from '~/lib/developer-api'

const props = withDefaults(
  defineProps<{
    operation: ApiOperation
    initialOpen?: boolean
  }>(),
  { initialOpen: false },
)

const open = ref(props.initialOpen)

const disclosureLabel = computed(() =>
  props.operation.summary ? `${props.operation.path} — ${props.operation.summary}` : props.operation.path,
)

const hasResponses = computed(() =>
  Boolean(props.operation.responses && Object.keys(props.operation.responses).length > 0),
)

function methodVariant(method: ApiHttpMethod) {
  if (method === 'get') return 'success' as const
  if (method === 'post') return 'default' as const
  if (method === 'delete') return 'destructive' as const
  if (method === 'put' || method === 'patch') return 'secondary' as const
  return 'outline' as const
}
</script>
<template>
  <Disclosure v-model:open="open" :label="disclosureLabel" class="list-row-virtual">
    <template #icon>
      <Badge :variant="methodVariant(operation.method)" class="shrink-0 font-mono uppercase">
        {{ operation.method }}
      </Badge>
    </template>

    <div class="grid min-w-0 gap-4">
      <dl class="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
        <KeyValue label="Methode" :value="operation.method.toUpperCase()" mono />
        <KeyValue label="Pfad" :value="operation.path" mono />
        <KeyValue label="Gruppe" :value="operation.tag" />
      </dl>

      <p v-if="operation.description" class="text-sm text-muted-foreground wrap-anywhere">
        {{ operation.description }}
      </p>

      <section class="grid min-w-0 gap-2">
        <h3 class="text-sm font-semibold">Parameter</h3>
        <div v-if="operation.parameters.length" class="grid gap-2">
          <div
            v-for="param in operation.parameters"
            :key="`${param.in}:${param.name}`"
            class="flex min-w-0 flex-wrap items-start justify-between gap-2 rounded-lg border border-hairline bg-canvas p-3"
          >
            <KeyValue :label="param.in" :value="param.name" mono class="min-w-0 flex-1 wrap-anywhere" />
            <div class="flex flex-wrap items-center gap-1.5">
              <Badge v-if="param.required" variant="destructive">Pflicht</Badge>
              <Badge v-else variant="outline">Optional</Badge>
            </div>
            <p v-if="param.description" class="w-full text-xs text-muted-foreground wrap-anywhere">
              {{ param.description }}
            </p>
          </div>
        </div>
        <EmptyHint v-else message="Keine Parameter dokumentiert." />
      </section>

      <section v-if="operation.requestBody !== undefined" class="grid min-w-0 gap-2">
        <h3 class="text-sm font-semibold">Anfragekörper</h3>
        <JsonPreview label="Anfrageformat" :value="operation.requestBody" />
      </section>

      <section class="grid min-w-0 gap-2">
        <h3 class="text-sm font-semibold">Antworten</h3>
        <JsonPreview v-if="hasResponses" label="Antwortformate" :value="operation.responses" />
        <EmptyHint v-else message="Keine Antwortformate dokumentiert." />
      </section>

      <div v-if="$slots.try" class="min-w-0 border-t border-hairline pt-4">
        <slot name="try" />
      </div>
    </div>
  </Disclosure>
</template>
