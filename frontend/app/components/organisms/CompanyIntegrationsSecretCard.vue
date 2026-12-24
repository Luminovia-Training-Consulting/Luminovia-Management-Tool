<script setup lang="ts">
import { portalCardClass } from '~/lib/tones'

defineProps<{
  secret: { kind: 'api_key' | 'webhook_secret'; label: string; value: string }
  copied: boolean
}>()

const emit = defineEmits<{
  copy: []
  dismiss: []
}>()
</script>

<template>
  <UCard
    :class="[portalCardClass({ accent: 'yellow' }), 'border-warning/60 bg-warning/10']"
    :ui="{ body: 'grid gap-3 p-4' }"
    role="status"
  >
    <div class="flex items-start gap-2">
      <UIcon name="i-lucide-shield-alert" class="mt-0.5 size-4 shrink-0 text-warning" aria-hidden="true" />
      <div class="min-w-0 flex-1 space-y-1">
        <p class="font-semibold">
          {{
            secret.kind === 'api_key'
              ? 'API-Schlüssel jetzt sichern'
              : 'Webhook-Signierschlüssel jetzt sichern'
          }}
          ({{ secret.label }})
        </p>
        <p class="text-xs text-muted-foreground">
          Dieses Geheimnis wird aus Sicherheitsgründen <strong>nur einmal</strong> angezeigt und kann später
          nicht erneut abgerufen werden. Verwahre es sicher im Zielsystem.
        </p>
      </div>
    </div>
    <div class="flex flex-wrap items-center gap-2">
      <code
        class="min-w-0 flex-1 rounded-lg border border-hairline bg-elevated px-3 py-2 font-mono text-xs break-all select-all"
      >
        {{ secret.value }}
      </code>
      <UButton
        type="button"
        size="sm"
        color="neutral"
        variant="outline"
        :icon="copied ? 'i-lucide-check' : 'i-lucide-copy'"
        class="rounded-full"
        @click="emit('copy')"
      >
        {{ copied ? 'Kopiert' : 'Kopieren' }}
      </UButton>
      <UButton
        type="button"
        size="sm"
        color="neutral"
        variant="ghost"
        class="rounded-full"
        @click="emit('dismiss')"
      >
        Verstanden, ausblenden
      </UButton>
    </div>
  </UCard>
</template>
