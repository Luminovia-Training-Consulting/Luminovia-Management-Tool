<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import {
  canCheckCompanySetup,
  type Company,
  type CompanyEmployee,
  type CompanySetup,
} from '~/lib/company-directory'
import { downloadCsv } from '~/lib/csv-export'
import { formatDateTimeDe } from '~/lib/format-cache'
import type { AccountStatusMeta } from '~/lib/people-directory'

const props = defineProps<{
  actor: string
  company: Company
  rows: CompanyEmployee[]
  loading: boolean
  more: boolean
  busy: string
  states: Record<string, CompanySetup>
  memberMeta?: Record<string, AccountStatusMeta>
  memberMetaLoading?: boolean
  failure?: 'unavailable' | 'denied'
  canDelete?: boolean
  canUnlink?: boolean
}>()
const emit = defineEmits<{
  load: []
  'refresh-meta': []
  setup: [member: CompanyEmployee]
  'bulk-setup': [members: CompanyEmployee[]]
  remove: [member: CompanyEmployee]
  unlink: [member: CompanyEmployee]
  'bulk-unlink': [members: CompanyEmployee[]]
}>()
const pendingUnlink = ref<CompanyEmployee>()
const confirmBulkUnlink = ref(false)
const selectedIds = shallowRef<string[]>([])

watch(
  () => props.rows,
  (nextRows) => {
    const valid = new Set(nextRows.map((row) => row.id))
    const pruned = selectedIds.value.filter((id) => valid.has(id))
    if (pruned.length !== selectedIds.value.length) selectedIds.value = pruned
  },
)

const selectedSet = computed(() => new Set(selectedIds.value))
const selectedMembers = computed(() => props.rows.filter((row) => selectedSet.value.has(row.id)))
const selectableRows = computed(() =>
  props.rows.filter(
    (row) =>
      canCheckCompanySetup(props.company, row, props.actor) ||
      (props.canUnlink && row.can_manage && row.id !== props.actor),
  ),
)
const bulkEligibleSetup = computed(() =>
  selectedMembers.value.filter(
    (row) =>
      canCheckCompanySetup(props.company, row, props.actor) &&
      (!props.states[row.id] ||
        props.states[row.id] === 'eligible' ||
        props.states[row.id] === 'unavailable'),
  ),
)
const bulkEligibleUnlink = computed(() =>
  selectedMembers.value.filter((row) => props.canUnlink && row.can_manage && row.id !== props.actor),
)

function toggleSelect(id: string, checked: boolean) {
  if (checked) {
    if (!selectedIds.value.includes(id)) selectedIds.value = [...selectedIds.value, id]
  } else {
    selectedIds.value = selectedIds.value.filter((item) => item !== id)
  }
}

function selectAll() {
  selectedIds.value = selectableRows.value.map((row) => row.id)
}

function clearSelection() {
  selectedIds.value = []
}

function confirmUnlink() {
  const member = pendingUnlink.value
  pendingUnlink.value = undefined
  if (member) emit('unlink', member)
}

function runBulkUnlink() {
  confirmBulkUnlink.value = false
  const targets = [...bulkEligibleUnlink.value]
  selectedIds.value = []
  if (targets.length) emit('bulk-unlink', targets)
}

function runBulkSetup() {
  const targets = [...bulkEligibleSetup.value]
  selectedIds.value = []
  if (targets.length) emit('bulk-setup', targets)
}

const inviteStatusLabels: Readonly<Record<string, string>> = {
  sent: 'Einladung gesendet',
  failed: 'Mail-Zustellung fehlgeschlagen',
  pending: 'Ausstehend',
  accepted: 'Angenommen',
  expired: 'Abgelaufen',
  revoked: 'Widerrufen',
}

function formatInviteStatus(meta: AccountStatusMeta | undefined): string {
  if (meta?.email_confirmed_at) return 'Bestätigt'
  const status = meta?.invite_status
  if (!status) return ''
  return inviteStatusLabels[status] ?? status
}

function exportMembersCsv() {
  const targets = selectedMembers.value.length ? selectedMembers.value : props.rows
  if (!targets.length) return
  downloadCsv(
    `luminovia-mitarbeitende-${props.company.id.slice(0, 8)}.csv`,
    ['Name', 'E-Mail', 'Status', 'E-Mail bestätigt', 'Einladungsstatus', 'Zuletzt aktiv', 'Benutzer-ID'],
    targets.map((member) => {
      const meta = metaFor(member.id)
      return [
        member.display_name || 'Firmenkonto',
        meta?.email ?? '',
        member.active ? 'Aktiv' : 'Deaktiviert',
        meta?.email_confirmed_at ?? '',
        formatInviteStatus(meta),
        meta?.last_sign_in_at ?? '',
        member.id,
      ]
    }),
  )
}

const labels: Record<CompanySetup, string> = {
  eligible: 'Ersteinrichtung offen',
  restricted: 'Für dieses Konto ist kein Einrichtungslink verfügbar.',
  requested: 'Bestätigungsmail angefordert. Bitte auch den Spamordner prüfen.',
  denied: 'Keine Berechtigung für dieses Konto.',
  changed: 'Die Zuordnung hat sich geändert. Öffne das Unternehmen erneut.',
  unavailable: 'Anfrage fehlgeschlagen. Prüfe den Kontostatus erneut.',
}
function metaFor(id: string) {
  return props.memberMeta?.[id]
}
</script>

<template>
  <section class="space-y-3 border-t border-hairline pt-4" aria-label="Mitarbeitendenkonten">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-semibold">Mitarbeitendenkonten</h3>
      <div v-if="rows.length" class="flex flex-wrap items-center gap-2">
        <UButton
          v-if="selectableRows.length"
          type="button"
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="!!busy || loading || selectedIds.length === selectableRows.length"
          @click="selectAll"
        >
          Alle auswählen
        </UButton>
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="rounded-full"
          :disabled="loading"
          @click="exportMembersCsv"
        >
          CSV exportieren
        </UButton>
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="!!memberMetaLoading || loading"
          @click="$emit('refresh-meta')"
        >
          <UIcon
            name="i-lucide-refresh-cw"
            class="size-3.5 shrink-0"
            :class="memberMetaLoading && 'animate-spin'"
            aria-hidden="true"
          />
          Kontostatus prüfen
        </UButton>
      </div>
    </div>
    <div
      v-if="selectedIds.length"
      class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
      role="region"
      aria-label="Sammelaktionen für Mitarbeitende"
    >
      <span class="font-medium tabular-nums">{{ selectedIds.length }} ausgewählt</span>
      <UButton
        type="button"
        size="sm"
        color="neutral"
        variant="ghost"
        class="rounded-full"
        :disabled="!!busy || loading"
        @click="clearSelection"
      >
        Auswahl aufheben
      </UButton>
      <template v-if="selectedIds.length">
        <UButton
          v-if="bulkEligibleSetup.length"
          size="sm"
          color="primary"
          variant="soft"
          icon="i-lucide-mail"
          class="rounded-full"
          :disabled="!!busy || loading"
          @click="runBulkSetup"
        >
          Bestätigungsmail erneut senden ({{ bulkEligibleSetup.length }})
        </UButton>
        <UButton
          v-if="bulkEligibleUnlink.length"
          size="sm"
          color="error"
          variant="solid"
          class="rounded-full"
          :disabled="!!busy || loading"
          @click="confirmBulkUnlink = true"
        >
          Zuordnung aufheben ({{ bulkEligibleUnlink.length }})
        </UButton>
      </template>
    </div>
    <ul class="divide-y divide-hairline text-sm">
      <li v-for="member in rows" :key="member.id" class="space-y-2 py-3">
        <div class="flex flex-wrap items-center gap-2">
          <UCheckbox
            v-if="
              canCheckCompanySetup(company, member, actor) ||
              (canUnlink && member.can_manage && member.id !== actor)
            "
            class="shrink-0"
            :model-value="selectedSet.has(member.id)"
            :disabled="!!busy || loading"
            :aria-label="(member.display_name || 'Firmenkonto') + ' auswählen'"
            @update:model-value="toggleSelect(member.id, $event === true)"
          />
          <strong class="font-medium wrap-anywhere">{{ member.display_name || 'Firmenkonto' }}</strong>
          <UBadge
            :color="member.active ? 'success' : 'neutral'"
            :variant="member.active ? 'subtle' : 'soft'"
            >{{ member.active ? 'Aktiv' : 'Deaktiviert' }}</UBadge
          >
          <UBadge v-if="metaFor(member.id)?.email_confirmed_at" color="success" variant="subtle">
            E-Mail bestätigt · {{ formatDateTimeDe(metaFor(member.id)!.email_confirmed_at!) }}
          </UBadge>
          <UBadge v-else-if="metaFor(member.id)?.invite_status === 'failed'" color="error" variant="subtle">
            Mail-Zustellung fehlgeschlagen
          </UBadge>
          <UBadge v-else-if="metaFor(member.id)?.invite_status === 'sent'" color="warning" variant="subtle">
            Einladungsmail gesendet · Bestätigung offen
            <template v-if="metaFor(member.id)?.invite_sent_at">
              · {{ formatDateTimeDe(metaFor(member.id)!.invite_sent_at!) }}
            </template>
          </UBadge>
        </div>
        <p v-if="metaFor(member.id)?.email" class="text-xs text-muted wrap-anywhere">
          {{ metaFor(member.id)!.email }}
        </p>
        <p
          v-if="metaFor(member.id) && metaFor(member.id)!.last_sign_in_at !== undefined"
          class="text-xs text-muted tabular-nums"
        >
          {{
            metaFor(member.id)!.last_sign_in_at
              ? 'Zuletzt aktiv ' + formatDateTimeDe(metaFor(member.id)!.last_sign_in_at!)
              : 'Noch nicht angemeldet'
          }}
        </p>
        <p v-if="states[member.id]" role="status" class="text-xs text-muted">
          {{ labels[states[member.id]!] }}
        </p>
        <UButton
          v-if="
            canCheckCompanySetup(company, member, actor) &&
            (!states[member.id] || states[member.id] === 'eligible' || states[member.id] === 'unavailable')
          "
          color="neutral"
          variant="outline"
          :icon="states[member.id] === 'eligible' ? 'i-lucide-mail' : 'i-lucide-shield-check'"
          class="w-full whitespace-normal"
          :disabled="!!busy || loading"
          @click="$emit('setup', member)"
        >
          {{
            busy === member.id
              ? 'Anfrage läuft …'
              : states[member.id] === 'eligible'
                ? 'Bestätigungsmail erneut senden'
                : 'Einrichtung prüfen'
          }}
          <span class="sr-only"> für {{ member.display_name || 'Firmenkonto' }}</span>
        </UButton>
        <div class="flex flex-wrap items-center gap-2">
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            class="rounded-full"
            :to="'/admin/accounts?user=' + member.id"
          >
            Konto und Zuordnung verwalten
          </UButton>
          <UButton
            v-if="canUnlink && member.can_manage && member.id !== actor"
            color="neutral"
            variant="outline"
            size="sm"
            class="rounded-full"
            :disabled="!!busy || loading"
            @click="pendingUnlink = member"
          >
            Zuordnung aufheben
            <span class="sr-only"> für {{ member.display_name || 'Firmenkonto' }}</span>
          </UButton>
          <UButton
            v-if="canDelete && member.can_manage"
            color="error"
            variant="ghost"
            size="sm"
            class="rounded-full"
            :disabled="!!busy || loading"
            @click="$emit('remove', member)"
          >
            Konto löschen
            <span class="sr-only"> für {{ member.display_name || 'Firmenkonto' }}</span>
          </UButton>
        </div>
      </li>
    </ul>
    <AsyncState v-if="loading" state="loading" />
    <AsyncState v-else-if="failure" :state="failure" @retry="$emit('load')" />
    <p v-else-if="!rows.length" class="text-sm text-muted">Keine Mitarbeitendenkonten verknüpft.</p>
    <InfiniteSentinel v-else-if="more && !busy" @visible="$emit('load')" />
    <UModal
      :open="!!pendingUnlink"
      title="Zuordnung aufheben?"
      :description="`${pendingUnlink?.display_name || 'Firmenkonto'} wird von ${company.name} getrennt. Das Benutzerkonto selbst bleibt bestehen.`"
      @update:open="!$event && (pendingUnlink = undefined)"
    >
      <template #footer>
        <div class="flex w-full justify-end gap-2">
          <UButton color="neutral" variant="outline" @click="pendingUnlink = undefined">Abbrechen</UButton>
          <UButton color="error" variant="solid" @click="confirmUnlink">Zuordnung aufheben</UButton>
        </div>
      </template>
    </UModal>
    <UModal
      :open="confirmBulkUnlink"
      title="Ausgewählte Zuordnungen aufheben?"
      :description="`${bulkEligibleUnlink.length} ausgewählte Konten werden von ${company.name} getrennt. Die Benutzerkonten bleiben bestehen.`"
      @update:open="!$event && (confirmBulkUnlink = false)"
    >
      <template #footer>
        <div class="flex w-full justify-end gap-2">
          <UButton color="neutral" variant="outline" @click="confirmBulkUnlink = false">Abbrechen</UButton>
          <UButton color="error" variant="solid" @click="runBulkUnlink">Zuordnungen aufheben</UButton>
        </div>
      </template>
    </UModal>
  </section>
</template>
