<script setup lang="ts">
import { onScopeDispose } from 'vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { useInstallation } from '~/composables/useInstallation'
import { readLicence } from '~/lib/academy-admin'
import { fileSize } from '~/lib/files'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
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
  <Card v-if="value" accent="blue" class="grid grid-cols-2 gap-4 rounded-2xl text-sm lg:grid-cols-4">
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
  </Card>
  <Button v-else-if="status === 'unavailable'" variant="outline" shape="pill" @click="reload"
    >Lizenz erneut laden</Button
  >
</template>
