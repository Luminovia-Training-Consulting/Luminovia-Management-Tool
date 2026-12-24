<script setup lang="ts">
import { computed } from 'vue'
import KeyValue from '~/components/atoms/KeyValue.vue'
import type { LtiSelection } from '~/lib/lti'
import { portalCardClass } from '~/lib/tones'

const props = defineProps<{
  selection: LtiSelection
  busy?: boolean
  published?: boolean
  error?: string
}>()

const emit = defineEmits<{
  publish: []
}>()

const isPublished = computed(() => Boolean(props.published || props.selection.published))
</script>

<template>
  <UCard :class="[portalCardClass({ accent: 'lilac' }), 'rounded-2xl']" :ui="{ body: 'space-y-4' }">
    <template v-if="selection.title">
      <div class="space-y-3">
        <h2 class="font-display text-lg font-semibold tracking-tight wrap-anywhere">{{ selection.title }}</h2>
        <dl class="space-y-3">
          <KeyValue label="Ziel-URL des Kurslinks">
            <span class="break-all">{{ selection.target_uri ?? '—' }}</span>
          </KeyValue>
          <KeyValue
            v-if="selection.line_item"
            label="Notenspalte"
            :value="`${selection.line_item.label} · maximal ${selection.line_item.maximum} Punkte`"
          />
        </dl>
        <UAlert
          v-if="isPublished"
          color="success"
          variant="subtle"
          role="status"
          description="Auswahl veröffentlicht. Das Lernmaterial ist im Kurs verfügbar."
        />
        <UButton
          type="button"
          color="primary"
          variant="solid"
          class="rounded-full"
          :disabled="Boolean(busy || isPublished)"
          @click="emit('publish')"
        >
          Auswahl veröffentlichen
        </UButton>
      </div>
    </template>
    <UAlert
      v-else
      color="info"
      variant="subtle"
      role="status"
      description="Das Werkzeug hat kein Lernmaterial zurückgegeben."
    />
    <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />
    <div v-if="$slots.footer" class="pt-1">
      <slot name="footer" />
    </div>
  </UCard>
</template>
