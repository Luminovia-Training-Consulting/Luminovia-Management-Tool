<script setup lang="ts">
import type { LtiTool } from '~/lib/lti'
import { portalCardClass } from '~/lib/tones'

defineProps<{
  tools: LtiTool[]
  busy: boolean
}>()

const emit = defineEmits<{
  launch: [registration: string, resource?: string]
}>()
</script>

<template>
  <UCard v-if="tools.length" :class="portalCardClass({ accent: 'lilac' })" :ui="{ body: 'space-y-3' }">
    <ul class="space-y-3">
      <li v-for="tool in tools" :key="tool.id" class="space-y-2">
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :aria-label="`${tool.title} öffnen`"
          :disabled="busy"
          @click="emit('launch', tool.id)"
        >
          {{ tool.title }}
        </UButton>
        <ul v-if="tool.links?.length" class="space-y-1 pl-4">
          <li v-for="link in tool.links" :key="link.id">
            <UButton
              type="button"
              color="neutral"
              variant="ghost"
              size="sm"
              class="rounded-full"
              :aria-label="`${link.title} öffnen`"
              :disabled="busy"
              @click="emit('launch', tool.id, link.id)"
            >
              {{ link.title }}
            </UButton>
          </li>
        </ul>
      </li>
    </ul>
  </UCard>
  <UEmpty
    v-else
    role="status"
    variant="outline"
    description="Für diesen Kurs sind keine Lernwerkzeuge verfügbar."
  />
</template>
