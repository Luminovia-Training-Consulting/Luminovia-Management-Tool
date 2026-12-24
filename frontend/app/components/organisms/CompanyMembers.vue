<script setup lang="ts">
import { Download, Mail, RefreshCw, ShieldCheck } from 'lucide-vue-next'
import { computed, ref, shallowRef, watch } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Dialog from '~/components/ui/Dialog.vue'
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
        <Button variant="outline" size="sm" shape="pill" :disabled="loading" @click="exportMembersCsv">
          <Download class="size-3.5" aria-hidden="true" />
          CSV exportieren
        </Button>
        <Button
          variant="outline"
          size="sm"
          shape="pill"
          :disabled="!!memberMetaLoading || loading"
          @click="$emit('refresh-meta')"
        >
          <RefreshCw class="size-3.5" :class="memberMetaLoading && 'animate-spin'" aria-hidden="true" />
          Kontostatus prüfen
        </Button>
      </div>
    </div>
    <div
      v-if="selectableRows.length"
      class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
      role="region"
      aria-label="Sammelaktionen für Mitarbeitende"
    >
      <span class="font-medium tabular-nums">{{ selectedIds.length }} ausgewählt</span>
      <Button
        size="sm"
        variant="outline"
        shape="pill"
        :disabled="!!busy || loading || selectedIds.length === selectableRows.length"
        @click="selectAll"
      >
        Alle auswählen
      </Button>
      <Button
        v-if="selectedIds.length"
        size="sm"
        variant="ghost"
        shape="pill"
        :disabled="!!busy || loading"
        @click="clearSelection"
      >
        Auswahl aufheben
      </Button>
      <template v-if="selectedIds.length">
        <Button
          v-if="bulkEligibleSetup.length"
          size="sm"
          variant="tinted"
          shape="pill"
          :disabled="!!busy || loading"
          @click="runBulkSetup"
        >
          <Mail class="size-3.5" aria-hidden="true" />
          Bestätigungsmail erneut senden ({{ bulkEligibleSetup.length }})
        </Button>
        <Button
          v-if="bulkEligibleUnlink.length"
          size="sm"
          variant="destructive"
          shape="pill"
          :disabled="!!busy || loading"
          @click="confirmBulkUnlink = true"
        >
          Zuordnung aufheben ({{ bulkEligibleUnlink.length }})
        </Button>
      </template>
    </div>
    <ul class="divide-y divide-hairline text-sm">
      <li v-for="member in rows" :key="member.id" class="space-y-2 py-3">
        <div class="flex flex-wrap items-center gap-2">
          <Checkbox
            v-if="
              canCheckCompanySetup(company, member, actor) ||
              (canUnlink && member.can_manage && member.id !== actor)
            "
            class="shrink-0"
            :model-value="selectedSet.has(member.id)"
            :disabled="!!busy || loading"
            :aria-label="(member.display_name || 'Firmenkonto') + ' auswählen'"
            @update:model-value="toggleSelect(member.id, Boolean($event))"
          />
          <strong class="font-medium wrap-anywhere">{{ member.display_name || 'Firmenkonto' }}</strong>
          <Badge :variant="member.active ? 'success' : 'secondary'">{{
            member.active ? 'Aktiv' : 'Deaktiviert'
          }}</Badge>
          <Badge v-if="metaFor(member.id)?.email_confirmed_at" variant="success">
            E-Mail bestätigt · {{ formatDateTimeDe(metaFor(member.id)!.email_confirmed_at!) }}
          </Badge>
          <Badge v-else-if="metaFor(member.id)?.invite_status === 'failed'" variant="destructive">
            Mail-Zustellung fehlgeschlagen
          </Badge>
          <Badge v-else-if="metaFor(member.id)?.invite_status === 'sent'" variant="warning">
            Einladungsmail gesendet · Bestätigung offen
            <template v-if="metaFor(member.id)?.invite_sent_at">
              · {{ formatDateTimeDe(metaFor(member.id)!.invite_sent_at!) }}
            </template>
          </Badge>
        </div>
        <p v-if="metaFor(member.id)?.email" class="text-xs text-muted-foreground wrap-anywhere">
          {{ metaFor(member.id)!.email }}
        </p>
        <p
          v-if="metaFor(member.id) && metaFor(member.id)!.last_sign_in_at !== undefined"
          class="text-xs text-muted-foreground tabular-nums"
        >
          {{
            metaFor(member.id)!.last_sign_in_at
              ? 'Zuletzt aktiv ' + formatDateTimeDe(metaFor(member.id)!.last_sign_in_at!)
              : 'Noch nicht angemeldet'
          }}
        </p>
        <p v-if="states[member.id]" role="status" class="text-xs text-muted-foreground">
          {{ labels[states[member.id]!] }}
        </p>
        <Button
          v-if="
            canCheckCompanySetup(company, member, actor) &&
            (!states[member.id] || states[member.id] === 'eligible' || states[member.id] === 'unavailable')
          "
          variant="outline"
          class="w-full whitespace-normal"
          :disabled="!!busy || loading"
          @click="$emit('setup', member)"
        >
          <component :is="states[member.id] === 'eligible' ? Mail : ShieldCheck" aria-hidden="true" />
          {{
            busy === member.id
              ? 'Anfrage läuft …'
              : states[member.id] === 'eligible'
                ? 'Bestätigungsmail erneut senden'
                : 'Einrichtung prüfen'
          }}
          <span class="sr-only"> für {{ member.display_name || 'Firmenkonto' }}</span>
        </Button>
        <div class="flex flex-wrap items-center gap-2">
          <Button variant="outline" size="sm" shape="pill" as-child>
            <NuxtLink :to="'/admin/accounts?user=' + member.id">Konto und Zuordnung verwalten</NuxtLink>
          </Button>
          <Button
            v-if="canUnlink && member.can_manage && member.id !== actor"
            variant="outline"
            size="sm"
            shape="pill"
            :disabled="!!busy || loading"
            @click="pendingUnlink = member"
          >
            Zuordnung aufheben
            <span class="sr-only"> für {{ member.display_name || 'Firmenkonto' }}</span>
          </Button>
          <Button
            v-if="canDelete && member.can_manage"
            variant="ghost"
            size="sm"
            shape="pill"
            class="text-danger"
            :disabled="!!busy || loading"
            @click="$emit('remove', member)"
          >
            Konto löschen
            <span class="sr-only"> für {{ member.display_name || 'Firmenkonto' }}</span>
          </Button>
        </div>
      </li>
    </ul>
    <AsyncState v-if="loading" state="loading" />
    <AsyncState v-else-if="failure" :state="failure" @retry="$emit('load')" />
    <p v-else-if="!rows.length" class="text-sm text-muted-foreground">
      Keine Mitarbeitendenkonten verknüpft.
    </p>
    <InfiniteSentinel v-else-if="more && !busy" @visible="$emit('load')" />
    <Dialog
      :open="!!pendingUnlink"
      title="Zuordnung aufheben?"
      :description="`${pendingUnlink?.display_name || 'Firmenkonto'} wird von ${company.name} getrennt. Das Benutzerkonto selbst bleibt bestehen.`"
      @update:open="!$event && (pendingUnlink = undefined)"
    >
      <template #footer>
        <div class="flex justify-end gap-2">
          <Button variant="outline" @click="pendingUnlink = undefined">Abbrechen</Button>
          <Button variant="destructive" @click="confirmUnlink">Zuordnung aufheben</Button>
        </div>
      </template>
    </Dialog>
    <Dialog
      :open="confirmBulkUnlink"
      title="Ausgewählte Zuordnungen aufheben?"
      :description="`${bulkEligibleUnlink.length} ausgewählte Konten werden von ${company.name} getrennt. Die Benutzerkonten bleiben bestehen.`"
      @update:open="!$event && (confirmBulkUnlink = false)"
    >
      <template #footer>
        <div class="flex justify-end gap-2">
          <Button variant="outline" @click="confirmBulkUnlink = false">Abbrechen</Button>
          <Button variant="destructive" @click="runBulkUnlink">Zuordnungen aufheben</Button>
        </div>
      </template>
    </Dialog>
  </section>
</template>
