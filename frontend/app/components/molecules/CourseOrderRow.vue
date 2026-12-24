<script setup lang="ts">
import { computed } from 'vue'
import { Archive, ExternalLink, Pencil, ReceiptText, Trash2 } from 'lucide-vue-next'
import LecturerDirectLinks from '~/components/molecules/LecturerDirectLinks.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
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

defineEmits<{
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
</script>

<template>
  <li class="list-row-virtual space-y-2 rounded-lg border p-3">
    <h4 class="text-sm font-medium wrap-anywhere">{{ order.title }}</h4>
    <div class="flex flex-wrap items-center gap-2">
      <Badge variant="secondary">{{ statuses[order.status] ?? order.status }}</Badge>
      <Badge v-if="order.company_internal" variant="outline">Firmenintern</Badge>
      <span v-if="order.capacity && order.job_claims" class="text-xs text-muted-foreground">
        {{ order.job_claims.length }} von {{ order.capacity }} besetzt
      </span>
    </div>
    <div class="flex flex-wrap gap-2">
      <Button v-if="allowJobLink" as-child size="sm" variant="outline">
        <NuxtLink :to="{ path: '/jobs', query: { job: order.id } }">
          <ExternalLink class="size-4" aria-hidden="true" />
          Auftrag öffnen
        </NuxtLink>
      </Button>
      <Button
        v-if="showPrices && !order.company_internal"
        size="sm"
        variant="outline"
        class="w-fit"
        :disabled="price?.state === 'loading'"
        :aria-expanded="!!price"
        @click="$emit('priceRequest', order.id)"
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
      <Button
        v-if="canEdit"
        size="sm"
        variant="outline"
        :disabled="actionBusy"
        @click="$emit('edit', order.id)"
      >
        <Pencil class="size-4" aria-hidden="true" />
        Auftrag bearbeiten
      </Button>
      <Button
        v-if="canArchive"
        size="sm"
        variant="outline"
        :disabled="actionBusy"
        @click="$emit('archive', order.id)"
      >
        <Archive class="size-4" aria-hidden="true" />
        Archivieren
      </Button>
      <Button
        v-if="canDelete"
        size="sm"
        variant="outline"
        class="border-danger/35 text-danger hover:border-danger/60 hover:bg-danger/10 hover:text-danger"
        :disabled="actionBusy"
        @click="$emit('delete', order.id)"
      >
        <Trash2 class="size-4" aria-hidden="true" />
        Auftrag löschen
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
