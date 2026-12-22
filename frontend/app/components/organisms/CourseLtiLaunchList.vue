<script setup lang="ts">
import EmptyHint from '~/components/atoms/EmptyHint.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import type { LtiTool } from '~/lib/lti'

defineProps<{
  tools: LtiTool[]
  busy: boolean
}>()

const emit = defineEmits<{
  launch: [registration: string, resource?: string]
}>()
</script>

<template>
  <Card v-if="tools.length" accent="lilac" class="space-y-3 rounded-2xl">
    <ul class="space-y-3">
      <li v-for="tool in tools" :key="tool.id" class="space-y-2">
        <Button
          type="button"
          variant="outline"
          shape="pill"
          :aria-label="`${tool.title} öffnen`"
          :disabled="busy"
          @click="emit('launch', tool.id)"
        >
          {{ tool.title }}
        </Button>
        <ul v-if="tool.links?.length" class="space-y-1 pl-4">
          <li v-for="link in tool.links" :key="link.id">
            <Button
              type="button"
              variant="ghost"
              size="sm"
              shape="pill"
              :aria-label="`${link.title} öffnen`"
              :disabled="busy"
              @click="emit('launch', tool.id, link.id)"
            >
              {{ link.title }}
            </Button>
          </li>
        </ul>
      </li>
    </ul>
  </Card>
  <EmptyHint v-else message="Für diesen Kurs sind keine Lernwerkzeuge verfügbar." />
</template>
