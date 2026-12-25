<script setup lang="ts">
import { auditBadgeProps, formatAuditChangedField } from '~/composables/admin/useAdminAudit'
import { formatAuditAction, formatResourceKind, type AuditPage } from '~/lib/admin-audit'
import { portalCardClass } from '~/lib/tones'

defineProps<{
  items: AuditPage['items']
  busy: boolean
  copiedResourceId: string
  formatTimestamp: (iso: string) => string
}>()

const emit = defineEmits<{
  copyResourceId: [id: string]
}>()
</script>

<template>
  <UCard :class="[portalCardClass({ accent: 'lilac' }), 'overflow-hidden']" :ui="{ body: 'p-0' }">
    <ol class="divide-y divide-hairline/80" :aria-busy="busy">
      <li
        v-for="item in items"
        :key="item.id"
        class="list-row-virtual grid gap-1.5 p-4 text-sm wrap-anywhere"
      >
        <div class="flex flex-wrap items-center gap-2">
          <strong>{{ formatAuditAction(item.action).label }}</strong>
          <UBadge
            :color="auditBadgeProps(formatAuditAction(item.action).variant).color"
            :variant="auditBadgeProps(formatAuditAction(item.action).variant).variant"
          >
            {{ formatAuditAction(item.action).category }}
          </UBadge>
          <code
            class="rounded bg-surface-muted px-1.5 py-0.5 font-mono text-xs text-muted"
            :title="item.action"
            >{{ item.action }}</code
          >
        </div>
        <span class="tabular-nums"
          >{{ item.actor_name || '–' }} · {{ formatTimestamp(item.created_at) }}</span
        >
        <span v-if="item.resource_id" class="flex flex-wrap items-center gap-1.5 text-muted">
          <span v-if="item.resource_kind">{{ formatResourceKind(item.resource_kind) }}</span>
          <code class="font-mono text-xs tabular-nums">{{ item.resource_id }}</code>
          <UButton
            type="button"
            color="neutral"
            variant="ghost"
            size="sm"
            :icon="copiedResourceId === item.resource_id ? 'i-lucide-check' : 'i-lucide-copy'"
            class="h-6 min-h-6 rounded-full px-2 text-xs"
            :aria-label="`Ressourcen-ID kopieren: ${item.resource_id}`"
            @click="emit('copyResourceId', item.resource_id)"
          >
            {{ copiedResourceId === item.resource_id ? 'Kopiert' : 'Kopieren' }}
          </UButton>
        </span>
        <span v-if="item.changed_fields?.length" class="text-xs text-muted">
          Geänderte Felder:
          {{
            item.changed_fields
              .filter((f): f is string => Boolean(f))
              .map(formatAuditChangedField)
              .join(', ')
          }}
        </span>
        <span v-if="item.payment" class="font-medium tabular-nums"
          >{{ item.payment.amount }} {{ item.payment.currency }}</span
        >
      </li>
    </ol>
  </UCard>
</template>
