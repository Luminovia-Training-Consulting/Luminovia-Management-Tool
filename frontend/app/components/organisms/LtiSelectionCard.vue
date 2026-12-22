<script setup lang="ts">
import { computed } from 'vue'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import KeyValue from '~/components/atoms/KeyValue.vue'
import StatusNotice from '~/components/atoms/StatusNotice.vue'
import type { LtiSelection } from '~/lib/lti'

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
  <Card accent="lilac" class="space-y-4 rounded-2xl">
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
        <StatusNotice v-if="isPublished" tone="success">
          Auswahl veröffentlicht. Das Lernmaterial ist im Kurs verfügbar.
        </StatusNotice>
        <Button type="button" shape="pill" :disabled="Boolean(busy || isPublished)" @click="emit('publish')">
          Auswahl veröffentlichen
        </Button>
      </div>
    </template>
    <StatusNotice v-else tone="info"> Das Werkzeug hat kein Lernmaterial zurückgegeben. </StatusNotice>
    <StatusNotice v-if="error" tone="destructive">{{ error }}</StatusNotice>
    <div v-if="$slots.footer" class="pt-1">
      <slot name="footer" />
    </div>
  </Card>
</template>
