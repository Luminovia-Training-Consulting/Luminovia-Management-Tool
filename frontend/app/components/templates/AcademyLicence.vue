<script setup lang="ts">
import { onScopeDispose } from 'vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { useInstallation } from '~/composables/useInstallation'
import { readLicence } from '~/lib/academy-admin'
import { fileSize } from '~/lib/files'
import { portalCardClass } from '~/lib/tones'
const { capabilities } = useInstallation()
const { value, status, reload } = useCourseQuery(
  () => (capabilities.value?.academy ? 'licence' : ''),
  (ctx) => readLicence(ctx, capabilities.value),
  { cacheKey: 'academy:licence' },
)
const refresh = setInterval(() => {
  if (value.value && !document.hidden) reload()
}, 30000)
onScopeDispose(() => clearInterval(refresh))
</script>
<template>
  <UCard
    v-if="value"
    :class="portalCardClass({ accent: 'blue' })"
    :ui="{ body: 'grid grid-cols-2 gap-4 p-5 text-sm lg:grid-cols-4' }"
  >
    <div>
      <h3 class="font-display font-semibold">
        {{ value.state === 'grace' ? 'Nachfrist bis' : 'Lizenz gültig bis' }}
      </h3>
      <span class="text-muted-foreground tabular-nums">{{
        new Date(value.state === 'grace' ? value.grace_until : value.expires_at).toLocaleDateString('de-DE')
      }}</span>
    </div>
    <div>
      <p class="font-display font-semibold">Belegte Konten</p>
      <span class="text-muted-foreground tabular-nums"
        >{{ value.seats.occupied }} von {{ value.seats.limit }}</span
      >
    </div>
    <div>
      <p class="font-display font-semibold">Speicher</p>
      <span class="text-muted-foreground tabular-nums"
        >{{ fileSize(value.storage.used_bytes) }} von {{ fileSize(value.storage.limit_bytes) }}</span
      >
    </div>
    <div>
      <p class="font-display font-semibold">API-Anfragen</p>
      <span class="text-muted-foreground tabular-nums">{{ value.api_requests_per_minute }} pro Minute</span>
    </div>
  </UCard>
  <UButton
    v-else-if="status === 'unavailable'"
    color="neutral"
    variant="outline"
    class="rounded-full"
    @click="reload"
    >Lizenz erneut laden</UButton
  >
</template>
