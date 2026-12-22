<script setup lang="ts">
import { Building2, Check, Mail, UserCheck } from 'lucide-vue-next'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import type { ParticipantInvitation } from '~/lib/participant-invitations'

defineProps<{
  invitations: readonly ParticipantInvitation[]
  busyId: string
  error: string
  notice: string
}>()

defineEmits<{ accept: [invitation: ParticipantInvitation] }>()

function formatExpiry(value: string) {
  const time = Date.parse(value)
  if (!Number.isFinite(time)) return value
  return new Intl.DateTimeFormat('de-DE', { dateStyle: 'medium' }).format(new Date(time))
}
</script>

<template>
  <Card
    v-if="invitations.length || notice || error"
    accent="mint"
    class="grid min-w-0 gap-3 rounded-2xl p-4 text-sm"
  >
    <div class="flex flex-wrap items-center gap-2">
      <Building2 class="size-4 text-tone" aria-hidden="true" />
      <h3 class="font-display font-semibold">Offene Unternehmenseinladungen</h3>
      <Badge v-if="invitations.length" variant="info" class="tabular-nums">{{ invitations.length }}</Badge>
    </div>
    <Alert v-if="notice" tone="success">{{ notice }}</Alert>
    <Alert v-if="error" tone="destructive">{{ error }}</Alert>
    <ul v-if="invitations.length" class="divide-y divide-hairline/80">
      <li
        v-for="item in invitations"
        :key="item.organisation_id + '-' + item.version"
        class="flex flex-wrap items-center justify-between gap-3 py-2.5"
      >
        <div class="grid min-w-0 gap-1 wrap-anywhere">
          <strong class="font-medium">{{ item.organisation_name }}</strong>
          <div class="flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground">
            <Badge variant="outline">
              <Mail v-if="item.source === 'email'" class="size-3" aria-hidden="true" />
              <UserCheck v-else class="size-3" aria-hidden="true" />
              {{ item.source === 'email' ? 'E-Mail-Einladung' : 'Luminovia-ID' }}
            </Badge>
            <span>Gültig bis {{ formatExpiry(item.expires_at) }}</span>
          </div>
        </div>
        <Button size="sm" shape="pill" :disabled="Boolean(busyId)" @click="$emit('accept', item)">
          <Check class="size-4" aria-hidden="true" />
          {{ busyId === item.organisation_id ? 'Wird bestätigt …' : 'Einladung annehmen' }}
        </Button>
      </li>
    </ul>
  </Card>
</template>
