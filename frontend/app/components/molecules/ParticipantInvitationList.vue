<script setup lang="ts">
import type { ParticipantInvitation } from '~/lib/participant-invitations'
import { formatDateDe } from '~/lib/format-cache'
import { portalCardClass } from '~/lib/tones'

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
  return formatDateDe(time)
}
</script>

<template>
  <UCard
    v-if="invitations.length || notice || error"
    :class="portalCardClass({ accent: 'mint' })"
    :ui="{ body: 'grid min-w-0 gap-3 p-4 text-sm' }"
  >
    <div class="flex flex-wrap items-center gap-2">
      <UIcon name="i-lucide-building-2" class="size-4 text-tone" aria-hidden="true" />
      <h3 class="font-display font-semibold">Offene Unternehmenseinladungen</h3>
      <UBadge v-if="invitations.length" color="info" variant="subtle" class="tabular-nums">{{
        invitations.length
      }}</UBadge>
    </div>
    <UAlert v-if="notice" color="success" variant="subtle" role="status" :description="notice" />
    <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />
    <ul v-if="invitations.length" class="divide-y divide-hairline/80">
      <li
        v-for="item in invitations"
        :key="item.organisation_id + '-' + item.version"
        class="flex flex-wrap items-center justify-between gap-3 py-2.5"
      >
        <div class="grid min-w-0 gap-1 wrap-anywhere">
          <strong class="font-medium">{{ item.organisation_name }}</strong>
          <div class="flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground">
            <UBadge color="neutral" variant="outline" class="gap-1">
              <UIcon
                :name="item.source === 'email' ? 'i-lucide-mail' : 'i-lucide-user-check'"
                class="size-3"
                aria-hidden="true"
              />
              {{ item.source === 'email' ? 'E-Mail-Einladung' : 'Luminovia-ID' }}
            </UBadge>
            <span>Gültig bis {{ formatExpiry(item.expires_at) }}</span>
          </div>
        </div>
        <UButton
          size="sm"
          icon="i-lucide-check"
          class="rounded-full"
          :disabled="Boolean(busyId)"
          @click="$emit('accept', item)"
        >
          {{ busyId === item.organisation_id ? 'Wird bestätigt …' : 'Einladung annehmen' }}
        </UButton>
      </li>
    </ul>
  </UCard>
</template>
