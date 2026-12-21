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
)
const refresh = setInterval(() => {
  if (value.value && !document.hidden) reload()
}, 30000)
onScopeDispose(() => clearInterval(refresh))
</script>
<template>
  <Card v-if="value" class="grid grid-cols-2 gap-4 text-sm lg:grid-cols-4">
    <div>
      <h2 class="font-semibold">{{ value.state === 'grace' ? 'Nachfrist bis' : 'Lizenz gültig bis' }}</h2>
      {{
        new Date(value.state === 'grace' ? value.grace_until : value.expires_at).toLocaleDateString('de-DE')
      }}
    </div>
    <div>
      <p class="font-semibold">Belegte Konten</p>
      {{ value.seats.occupied }} von {{ value.seats.limit }}
    </div>
    <div>
      <p class="font-semibold">Speicher</p>
      {{ fileSize(value.storage.used_bytes) }} von {{ fileSize(value.storage.limit_bytes) }}
    </div>
    <div>
      <p class="font-semibold">API-Anfragen</p>
      {{ value.api_requests_per_minute }} pro Minute
    </div>
  </Card>
  <Button v-else-if="status === 'unavailable'" variant="outline" @click="reload">Lizenz erneut laden</Button>
</template>
