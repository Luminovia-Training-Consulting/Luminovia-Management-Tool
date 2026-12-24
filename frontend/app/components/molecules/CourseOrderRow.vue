<script setup lang="ts">
import { computed } from 'vue'
import { Archive, ExternalLink, MoreHorizontal, Pencil, ReceiptText, Trash2 } from 'lucide-vue-next'
import LecturerDirectLinks from '~/components/molecules/LecturerDirectLinks.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import DropdownMenu, { type MenuActionItem } from '~/components/ui/DropdownMenu.vue'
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

const manageItems = computed<MenuActionItem[]>(() => [
  ...(props.canEdit
    ? [
        {
          key: 'edit',
          label: 'Auftrag bearbeiten',
          icon: Pencil,
          disabled: props.actionBusy,
        } satisfies MenuActionItem,
      ]
    : []),
  ...(props.canArchive
    ? [
        {
          key: 'archive',
          label: 'Archivieren',
          icon: Archive,
          disabled: props.actionBusy,
        } satisfies MenuActionItem,
      ]
    : []),
  ...(props.canDelete
    ? [
        {
          key: 'delete',
          label: 'Auftrag löschen',
          icon: Trash2,
          destructive: true,
          disabled: props.actionBusy,
          separatorBefore: Boolean(props.canEdit || props.canArchive),
        } satisfies MenuActionItem,
      ]
    : []),
])

function onManageAction(key: string) {
  if (key === 'edit') emit('edit', props.order.id)
  else if (key === 'archive') emit('archive', props.order.id)
  else if (key === 'delete') emit('delete', props.order.id)
}
</script>

<template>
  <li class="list-row-virtual space-y-2 rounded-lg border p-3">
    <div class="flex items-start justify-between gap-2">
      <h4 class="min-w-0 text-sm font-medium wrap-anywhere">{{ order.title }}</h4>
      <DropdownMenu v-if="manageItems.length" :items="manageItems" align="end" @select="onManageAction">
        <template #trigger>
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            shape="pill"
            class="size-8 shrink-0"
            :disabled="actionBusy"
            :aria-label="'Aktionen für ' + order.title"
          >
            <MoreHorizontal class="size-4" aria-hidden="true" />
          </Button>
        </template>
      </DropdownMenu>
    </div>
    <div class="flex flex-wrap items-center gap-2">
      <Badge variant="secondary">{{ statuses[order.status] ?? order.status }}</Badge>
      <Badge v-if="order.company_internal" variant="outline">Firmenintern</Badge>
      <span v-if="order.capacity && order.job_claims" class="text-xs text-muted-foreground">
        {{ order.job_claims.length }} von {{ order.capacity }} besetzt
      </span>
    </div>
    <div v-if="allowJobLink || (showPrices && !order.company_internal)" class="flex flex-wrap gap-2">
      <Button v-if="allowJobLink" as-child size="sm" variant="outline" shape="pill">
        <NuxtLink :to="{ path: '/jobs', query: { job: order.id } }">
          <ExternalLink class="size-4" aria-hidden="true" />
          Auftrag öffnen
        </NuxtLink>
      </Button>
      <Button
        v-if="showPrices && !order.company_internal"
        size="sm"
        variant="outline"
        shape="pill"
        class="w-fit"
        :disabled="price?.state === 'loading'"
        :aria-expanded="!!price"
        @click="emit('priceRequest', order.id)"
      >
        <ReceiptText aria-hidden="true" />
        {{
          price?.state === 'loading'
            ? 'Lädt …'
            : price?.state === 'unavailable'
              ? 'Erneut versuchen'
              : price
                ? 'Preis ausblenden'
                : 'Preis anzeigen'
        }}
      </Button>
    </div>
    <div v-for="(claim, index) in order.job_claims" :key="index" class="grid gap-1 text-xs wrap-anywhere">
      <p>{{ claim.profiles?.display_name || 'Lehrkraft bestätigt' }}</p>
      <LecturerDirectLinks
        v-if="claim.lecturer_id && claim.lecturer_id !== actor"
        :lecturer-id="claim.lecturer_id"
      />
    </div>
    <div v-if="price" class="space-y-1 text-xs text-muted-foreground" aria-live="polite">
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
