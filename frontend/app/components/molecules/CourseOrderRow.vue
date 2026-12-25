<script setup lang="ts">
import type { DropdownMenuItem } from '@nuxt/ui'
import { computed } from 'vue'
import LecturerDirectLinks from '~/components/molecules/LecturerDirectLinks.vue'
import { useSessionRoles } from '~/composables/useSessionRoles'
import type { CourseOrder, PriceView } from '~/lib/course-library'

const props = withDefaults(
  defineProps<{
    order: CourseOrder
    showPrices: boolean
    price?: PriceView
    actor?: string
    canOpenJob?: boolean | null
    canEdit?: boolean
    canArchive?: boolean
    canDelete?: boolean
    actionBusy?: boolean
  }>(),
  { canOpenJob: null, canEdit: false, canArchive: false, canDelete: false, actionBusy: false },
)

const emit = defineEmits<{
  priceRequest: [id: string]
  edit: [id: string]
  archive: [id: string]
  delete: [id: string]
}>()

// Reuse already-fetched session roles without triggering extra RPCs for admin/staff flows.
const { roles, loaded } = useSessionRoles(() => false)
const allowJobLink = computed(() => {
  if (props.canOpenJob !== null) return props.canOpenJob
  if (!loaded.value || !roles.value.length) return true
  const pureClient =
    roles.value.includes('client') &&
    !roles.value.some((r) => ['admin', 'management', 'owner', 'lecturer', 'senior_lecturer'].includes(r))
  return !pureClient
})

const statuses: Record<string, string> = {
  draft: 'Entwurf',
  published: 'Veröffentlicht',
  filled: 'Besetzt',
  archived: 'Archiviert',
}

const manageItems = computed<DropdownMenuItem[][]>(() => {
  const primary: DropdownMenuItem[] = [
    ...(props.canEdit
      ? [
          {
            label: 'Auftrag bearbeiten',
            icon: 'i-lucide-pencil',
            disabled: props.actionBusy,
            onSelect: () => emit('edit', props.order.id),
          } satisfies DropdownMenuItem,
        ]
      : []),
    ...(props.canArchive
      ? [
          {
            label: 'Archivieren',
            icon: 'i-lucide-archive',
            disabled: props.actionBusy,
            onSelect: () => emit('archive', props.order.id),
          } satisfies DropdownMenuItem,
        ]
      : []),
  ]
  const destructive: DropdownMenuItem[] = props.canDelete
    ? [
        {
          label: 'Auftrag löschen',
          icon: 'i-lucide-trash-2',
          color: 'error',
          disabled: props.actionBusy,
          onSelect: () => emit('delete', props.order.id),
        } satisfies DropdownMenuItem,
      ]
    : []
  return [primary, destructive].filter((group) => group.length > 0)
})
</script>

<template>
  <li class="list-row-virtual space-y-2 rounded-lg border p-3">
    <div class="flex items-start justify-between gap-2">
      <h4 class="min-w-0 text-sm font-medium wrap-anywhere">{{ order.title }}</h4>
      <UDropdownMenu v-if="manageItems.length" :items="manageItems" :content="{ align: 'end' }">
        <UButton
          type="button"
          color="neutral"
          variant="ghost"
          size="xs"
          square
          icon="i-lucide-ellipsis"
          class="size-11 min-h-11 shrink-0 justify-center rounded-full lg:size-8 lg:min-h-8"
          :disabled="actionBusy"
          :aria-label="'Aktionen für ' + order.title"
        />
      </UDropdownMenu>
    </div>
    <div class="flex flex-wrap items-center gap-2">
      <UBadge color="neutral" variant="subtle">{{ statuses[order.status] ?? order.status }}</UBadge>
      <UBadge v-if="order.company_internal" color="neutral" variant="outline">Firmenintern</UBadge>
      <span v-if="order.capacity && order.job_claims" class="text-xs text-muted">
        {{ order.job_claims.length }} von {{ order.capacity }} besetzt
      </span>
    </div>
    <div v-if="allowJobLink || (showPrices && !order.company_internal)" class="flex flex-wrap gap-2">
      <UButton
        v-if="allowJobLink"
        :to="{ path: '/jobs', query: { job: order.id } }"
        size="sm"
        color="neutral"
        variant="outline"
        icon="i-lucide-external-link"
        class="rounded-full"
      >
        Auftrag öffnen
      </UButton>
      <UButton
        v-if="showPrices && !order.company_internal"
        size="sm"
        color="neutral"
        variant="outline"
        icon="i-lucide-receipt-text"
        class="w-fit rounded-full"
        :disabled="price?.state === 'loading'"
        :aria-expanded="!!price"
        @click="emit('priceRequest', order.id)"
      >
        {{
          price?.state === 'loading'
            ? 'Lädt …'
            : price?.state === 'unavailable'
              ? 'Erneut versuchen'
              : price
                ? 'Preis ausblenden'
                : 'Preis anzeigen'
        }}
      </UButton>
    </div>
    <div v-for="(claim, index) in order.job_claims" :key="index" class="grid gap-1 text-xs wrap-anywhere">
      <p>{{ claim.profiles?.display_name || 'Lehrkraft bestätigt' }}</p>
      <LecturerDirectLinks
        v-if="claim.lecturer_id && claim.lecturer_id !== actor"
        :lecturer-id="claim.lecturer_id"
      />
    </div>
    <div v-if="price" class="space-y-1 text-xs text-muted" aria-live="polite">
      <p v-if="price.state === 'denied'">Keine Berechtigung für Preisdaten.</p>
      <p v-else-if="price.state === 'unavailable'">Preisdaten momentan nicht verfügbar.</p>
      <template v-else-if="price.state === 'ready'">
        <p v-if="!price.rows.length">Kein Preis hinterlegt.</p>
        <p v-for="(item, index) in price.rows" :key="index">
          {{ item.label }} · Gesamtpreis
          <strong class="block text-sm text-foreground tabular-nums">{{ item.value }}</strong>
        </p>
      </template>
    </div>
    <slot />
  </li>
</template>
