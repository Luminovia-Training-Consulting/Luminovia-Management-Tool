<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue'
import { academyLabels } from '~/lib/academy-admin'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { deCollator } from '~/lib/format-cache'
import type { AcademyAdministration, AcademyManagedAccount } from '~/lib/academy-schema'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import PortalToggleGroup, { type ToggleGroupChoice } from '~/components/atoms/PortalToggleGroup.vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import SearchField from '~/components/atoms/SearchField.vue'

const props = defineProps<{
  tab: 'accounts' | 'organisations'
  query: string
  limit: number
  writable: boolean
  busy?: boolean
  canCreateManagement: boolean
  currentUserId?: string
  accounts: AcademyManagedAccount[]
  organisations: AcademyAdministration['organisations']
  totalAccounts: number
  totalOrganisations: number
}>()

const emit = defineEmits<{
  'update:tab': [value: 'accounts' | 'organisations']
  'update:query': [value: string]
  loadMore: []
  openCreate: [kind: 'account' | 'organisation']
  openAccount: [
    payload: { kind: 'management' | 'active' | 'roles'; title: string; row: AcademyManagedAccount },
  ]
  bulkSetActive: [ids: string[], active: boolean]
}>()

const selectedIds = shallowRef<string[]>([])
const selectedOrgIds = shallowRef<string[]>([])
const confirmBulk = ref<'activate' | 'deactivate' | null>(null)
const roleFilter = ref('')
const statusFilter = ref<'all' | 'active' | 'inactive' | 'pending'>('all')
const accountSort = ref<'name_asc' | 'name_desc' | 'role_asc' | 'status'>('name_asc')
const orgSort = ref<'name_asc' | 'name_desc' | 'zone_asc'>('name_asc')
const copiedId = ref('')
let copiedTimer: ReturnType<typeof setTimeout> | undefined
onBeforeUnmount(() => clearTimeout(copiedTimer))

const roleOptions = computed(() => Object.entries(academyLabels))
const roleFilterItems = computed(() => [
  selectItem('Alle Rollen', ''),
  ...roleOptions.value.map(([roleKey, roleLabel]) => selectItem(roleLabel, roleKey)),
])
const accountSortItems: Array<{ label: string; value: 'name_asc' | 'name_desc' | 'role_asc' | 'status' }> = [
  { label: 'Name (A–Z)', value: 'name_asc' },
  { label: 'Name (Z–A)', value: 'name_desc' },
  { label: 'Rolle (A–Z)', value: 'role_asc' },
  { label: 'Status (Aktiv zuerst)', value: 'status' },
]
const orgSortItems: Array<{ label: string; value: 'name_asc' | 'name_desc' | 'zone_asc' }> = [
  { label: 'Name (A–Z)', value: 'name_asc' },
  { label: 'Name (Z–A)', value: 'name_desc' },
  { label: 'Zeitzone (A–Z)', value: 'zone_asc' },
]
const statusItems = computed<ToggleGroupChoice[]>(() => {
  const roleScoped = props.accounts.filter((row) => !roleFilter.value || row.role === roleFilter.value)
  const activeCount = roleScoped.filter((row) => row.active).length
  const inactiveCount = roleScoped.filter((row) => !row.active).length
  const pendingCount = roleScoped.filter((row) => row.active && !row.confirmed).length
  return [
    { value: 'all', label: `Alle (${roleScoped.length})` },
    { value: 'active', label: `Aktiv (${activeCount})` },
    { value: 'inactive', label: `Inaktiv (${inactiveCount})` },
    { value: 'pending', label: `Offen (${pendingCount})` },
  ]
})

const filteredAccounts = computed(() => {
  const list = props.accounts.filter((row) => {
    if (roleFilter.value && row.role !== roleFilter.value) return false
    if (statusFilter.value === 'active') return row.active
    if (statusFilter.value === 'inactive') return !row.active
    if (statusFilter.value === 'pending') return row.active && !row.confirmed
    return true
  })
  return [...list].sort((a, b) => {
    switch (accountSort.value) {
      case 'name_desc':
        return deCollator.compare(b.display_name, a.display_name)
      case 'role_asc':
        return (
          deCollator.compare(academyLabels[a.role], academyLabels[b.role]) ||
          deCollator.compare(a.display_name, b.display_name)
        )
      case 'status':
        return Number(b.active) - Number(a.active) || deCollator.compare(a.display_name, b.display_name)
      default:
        return deCollator.compare(a.display_name, b.display_name)
    }
  })
})

const sortedOrganisations = computed(() =>
  [...props.organisations].sort((a, b) => {
    switch (orgSort.value) {
      case 'name_desc':
        return deCollator.compare(b.name, a.name)
      case 'zone_asc':
        return deCollator.compare(a.time_zone, b.time_zone) || deCollator.compare(a.name, b.name)
      default:
        return deCollator.compare(a.name, b.name)
    }
  }),
)

let pendingBulk: { ids: Set<string>; targetActive: boolean } | null = null

watch([() => props.tab, () => props.query, roleFilter, statusFilter], () => {
  pendingBulk = null
  selectedIds.value = []
  selectedOrgIds.value = []
})

watch(
  () => props.accounts,
  (rows) => {
    if (!pendingBulk) return
    const pending = pendingBulk
    pendingBulk = null
    const stateMap = new Map(rows.map((row) => [row.id, row.active]))
    selectedIds.value = selectedIds.value.filter(
      (id) => !pending.ids.has(id) || stateMap.get(id) !== pending.targetActive,
    )
  },
)

const selectableAccounts = computed(() =>
  filteredAccounts.value.filter((row) => row.id !== props.currentUserId && row.can_set_active),
)
const selectedSet = computed(() => new Set(selectedIds.value))
const selectedOrgSet = computed(() => new Set(selectedOrgIds.value))

const activeSelectedCount = computed(() =>
  props.tab === 'accounts' ? selectedIds.value.length : selectedOrgIds.value.length,
)

const counts = (key: 'accounts' | 'organisations') =>
  key === 'accounts' ? props.totalAccounts : props.totalOrganisations
const visibleCount = () =>
  props.tab === 'accounts' ? filteredAccounts.value.length : sortedOrganisations.value.length

function onStatusChange(value: unknown) {
  if (value === 'all' || value === 'active' || value === 'inactive' || value === 'pending') {
    statusFilter.value = value
  }
}

async function copyId(id: string) {
  try {
    await navigator.clipboard.writeText(id)
    copiedId.value = id
    clearTimeout(copiedTimer)
    copiedTimer = setTimeout(() => {
      if (copiedId.value === id) copiedId.value = ''
    }, 2000)
  } catch {
    copiedId.value = ''
  }
}

function toggleSelect(id: string, checked: boolean) {
  if (checked) {
    if (!selectedIds.value.includes(id)) selectedIds.value = [...selectedIds.value, id]
  } else {
    selectedIds.value = selectedIds.value.filter((item) => item !== id)
  }
}

function selectAllVisible() {
  selectedIds.value = selectableAccounts.value.map((row) => row.id)
}

function clearSelection() {
  selectedIds.value = []
}

function toggleOrgSelect(id: string, checked: boolean) {
  if (checked) {
    if (!selectedOrgIds.value.includes(id)) selectedOrgIds.value = [...selectedOrgIds.value, id]
  } else {
    selectedOrgIds.value = selectedOrgIds.value.filter((item) => item !== id)
  }
}

function selectAllOrgs() {
  selectedOrgIds.value = sortedOrganisations.value.map((row) => row.id)
}

function clearOrgSelection() {
  selectedOrgIds.value = []
}

function runBulkAction() {
  const mode = confirmBulk.value
  confirmBulk.value = null
  if (!mode || !selectedIds.value.length) return
  const ids = [...selectedIds.value]
  const targetActive = mode === 'activate'
  pendingBulk = { ids: new Set(ids), targetActive }
  emit('bulkSetActive', ids, targetActive)
}

function exportCsv() {
  if (props.tab === 'accounts') {
    const selectedRows = selectedIds.value.length
      ? filteredAccounts.value.filter((row) => selectedSet.value.has(row.id))
      : filteredAccounts.value
    if (!selectedRows.length) return
    downloadCsv(
      'luminovia-akademiekonten.csv',
      ['Name', 'Rolle', 'Status', 'E-Mail bestätigt', 'Management delegiert', 'Benutzer-ID'],
      selectedRows.map((row) => [
        row.display_name,
        academyLabels[row.role],
        row.active ? 'Aktiv' : 'Inaktiv',
        row.confirmed ? 'Ja' : 'Nein',
        row.management_delegated ? 'Ja' : 'Nein',
        row.id,
      ]),
    )
  } else {
    const selectedRows = selectedOrgIds.value.length
      ? sortedOrganisations.value.filter((row) => selectedOrgSet.value.has(row.id))
      : sortedOrganisations.value
    if (!selectedRows.length) return
    downloadCsv(
      'luminovia-akademieorganisationen.csv',
      ['Name', 'Zeitzone', 'Organisations-ID'],
      selectedRows.map((row) => [row.name, row.time_zone, row.id]),
    )
  }
}

function exportJson() {
  if (props.tab === 'accounts') {
    const selectedRows = selectedIds.value.length
      ? filteredAccounts.value.filter((row) => selectedSet.value.has(row.id))
      : filteredAccounts.value
    if (!selectedRows.length) return
    saveBlob(
      new Blob(
        [
          JSON.stringify(
            {
              exported_at: new Date().toISOString(),
              count: selectedRows.length,
              accounts: selectedRows,
            },
            null,
            2,
          ),
        ],
        { type: 'application/json' },
      ),
      'luminovia-akademiekonten.json',
    )
  } else {
    const selectedRows = selectedOrgIds.value.length
      ? sortedOrganisations.value.filter((row) => selectedOrgSet.value.has(row.id))
      : sortedOrganisations.value
    if (!selectedRows.length) return
    saveBlob(
      new Blob(
        [
          JSON.stringify(
            {
              exported_at: new Date().toISOString(),
              count: selectedRows.length,
              organisations: selectedRows,
            },
            null,
            2,
          ),
        ],
        { type: 'application/json' },
      ),
      'luminovia-akademieorganisationen.json',
    )
  }
}

function actionLabel(row: AcademyManagedAccount, kind: 'active' | 'management') {
  return kind === 'active'
    ? row.active
      ? 'Konto sperren'
      : 'Konto reaktivieren'
    : row.management_delegated
      ? 'Managementrechte entziehen'
      : 'Managementrechte vergeben'
}
</script>
<template>
  <UCard :class="portalCardClass({ accent: 'mint' })" :ui="{ body: 'grid min-w-0 gap-4' }">
    <div
      class="flex w-fit max-w-full flex-wrap gap-1.5 rounded-2xl border border-hairline/80 bg-surface-muted/50 p-1.5"
    >
      <UButton
        v-for="key in ['accounts', 'organisations'] as const"
        :key="key"
        class="rounded-full"
        :icon="key === 'accounts' ? 'i-lucide-users-round' : 'i-lucide-building-2'"
        :aria-pressed="tab === key"
        :color="tab === key ? 'primary' : 'neutral'"
        :variant="tab === key ? 'soft' : 'ghost'"
        @click="emit('update:tab', key)"
        >{{ key === 'accounts' ? 'Akademiekonten' : 'Organisationen' }} · {{ counts(key) }}</UButton
      >
    </div>
    <div class="flex flex-wrap items-end gap-3">
      <div class="min-w-0 grow">
        <SearchField
          :model-value="query"
          label="Verzeichnis durchsuchen"
          @update:model-value="emit('update:query', $event ?? '')"
        />
      </div>
      <USelect
        v-if="tab === 'accounts'"
        :model-value="toSelectValue(roleFilter)"
        :items="roleFilterItems"
        value-key="value"
        label-key="label"
        class="w-full sm:w-44"
        aria-label="Akademierolle filtern"
        :disabled="busy"
        @update:model-value="roleFilter = fromSelectValue($event)"
      />
      <USelect
        v-if="tab === 'accounts'"
        v-model="accountSort"
        :items="accountSortItems"
        value-key="value"
        label-key="label"
        class="w-full sm:w-44"
        aria-label="Konten sortieren"
        :disabled="busy"
      />
      <USelect
        v-else
        v-model="orgSort"
        :items="orgSortItems"
        value-key="value"
        label-key="label"
        class="w-full sm:w-44"
        aria-label="Organisationen sortieren"
        :disabled="busy"
      />
      <UButton
        color="neutral"
        variant="outline"
        icon="i-lucide-download"
        class="rounded-full"
        :disabled="busy || !visibleCount()"
        @click="exportCsv"
      >
        CSV exportieren{{ activeSelectedCount ? ` (${activeSelectedCount})` : '' }}
      </UButton>
      <UButton
        color="neutral"
        variant="outline"
        icon="i-lucide-download"
        class="rounded-full"
        :disabled="busy || !visibleCount()"
        @click="exportJson"
      >
        JSON exportieren{{ activeSelectedCount ? ` (${activeSelectedCount})` : '' }}
      </UButton>
      <UButton
        v-if="writable && tab === 'accounts'"
        color="primary"
        variant="solid"
        icon="i-lucide-plus"
        class="rounded-full"
        :disabled="busy"
        @click="emit('openCreate', 'account')"
        >Konto anlegen</UButton
      >
      <UButton
        v-if="writable && tab === 'organisations'"
        color="primary"
        variant="solid"
        icon="i-lucide-plus"
        class="rounded-full"
        :disabled="busy"
        @click="emit('openCreate', 'organisation')"
        >Organisation anlegen</UButton
      >
    </div>
    <div v-if="tab === 'accounts'" class="flex flex-wrap items-center gap-2">
      <PortalToggleGroup
        :model-value="statusFilter"
        :items="statusItems"
        label="Kontostatus filtern"
        :disabled="busy"
        @update:model-value="onStatusChange"
      />
    </div>
    <div
      v-if="writable && tab === 'accounts' && selectableAccounts.length"
      class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
      role="region"
      aria-label="Sammelaktionen für Akademiekonten"
    >
      <span class="font-medium tabular-nums">{{ selectedIds.length }} ausgewählt</span>
      <UButton
        size="sm"
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="busy || selectedIds.length === selectableAccounts.length"
        @click="selectAllVisible"
      >
        Alle auswählen
      </UButton>
      <UButton
        v-if="selectedIds.length"
        size="sm"
        color="neutral"
        variant="ghost"
        class="rounded-full"
        :disabled="busy"
        @click="clearSelection"
      >
        Auswahl aufheben
      </UButton>
      <template v-if="selectedIds.length">
        <UButton
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="confirmBulk = 'activate'"
        >
          Ausgewählte aktivieren
        </UButton>
        <UButton
          size="sm"
          color="error"
          variant="solid"
          class="rounded-full"
          :disabled="busy"
          @click="confirmBulk = 'deactivate'"
        >
          Ausgewählte sperren
        </UButton>
      </template>
    </div>
    <div
      v-else-if="tab === 'organisations' && sortedOrganisations.length"
      class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
      role="region"
      aria-label="Auswahl für Organisationen"
    >
      <span class="font-medium tabular-nums">{{ selectedOrgIds.length }} ausgewählt</span>
      <span class="text-muted-foreground">für CSV-/JSON-Export</span>
      <UButton
        size="sm"
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="busy || selectedOrgIds.length === sortedOrganisations.length"
        @click="selectAllOrgs"
      >
        Alle auswählen
      </UButton>
      <UButton
        v-if="selectedOrgIds.length"
        size="sm"
        color="neutral"
        variant="ghost"
        class="rounded-full"
        :disabled="busy"
        @click="clearOrgSelection"
      >
        Auswahl aufheben
      </UButton>
    </div>
    <p v-if="!visibleCount()" class="text-sm text-muted-foreground">Keine passenden Einträge.</p>
    <ul v-else-if="tab === 'accounts'" class="divide-y divide-hairline/80 text-sm">
      <li
        v-for="row in filteredAccounts.slice(0, limit)"
        :key="row.id"
        class="list-row-virtual flex flex-wrap items-center justify-between gap-3 py-4"
      >
        <div class="flex min-w-0 items-start gap-3">
          <UCheckbox
            v-if="writable && row.id !== currentUserId && row.can_set_active"
            class="mt-0.5 shrink-0"
            :model-value="selectedSet.has(row.id)"
            :disabled="busy"
            :aria-label="row.display_name + ' auswählen'"
            @update:model-value="toggleSelect(row.id, $event === true)"
          />
          <div class="min-w-0">
            <h3 class="font-medium wrap-anywhere">{{ row.display_name }}</h3>
            <p class="mt-1 flex flex-wrap items-center gap-2 text-muted-foreground">
              {{ academyLabels[row.role] }}
              <UBadge
                :color="!row.active ? 'error' : row.confirmed ? 'success' : 'warning'"
                variant="subtle"
                >{{
                  !row.active ? 'Inaktiv' : row.confirmed ? 'Bestätigt' : 'Bestätigung ausstehend'
                }}</UBadge
              >
              <UButton
                type="button"
                size="sm"
                square
                color="neutral"
                variant="ghost"
                :icon="copiedId === row.id ? 'i-lucide-check' : 'i-lucide-copy'"
                class="min-h-0 size-9 rounded-full"
                :aria-label="'Benutzer-ID kopieren · ' + row.display_name"
                @click="copyId(row.id)"
              />
            </p>
          </div>
        </div>
        <div class="flex flex-wrap gap-2">
          <UButton
            v-if="canCreateManagement"
            size="sm"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            :aria-label="'Rollen · ' + row.display_name"
            @click="emit('openAccount', { kind: 'roles', row, title: 'Rollen verwalten' })"
            >Rollen</UButton
          >
          <template v-if="writable && row.id !== currentUserId">
            <UButton
              v-for="kind in (['active', 'management'] as const).filter((k) =>
                k === 'active' ? row.can_set_active : row.can_set_management,
              )"
              :key="kind"
              size="sm"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="busy"
              :aria-label="actionLabel(row, kind) + ' · ' + row.display_name"
              @click="emit('openAccount', { kind, row, title: actionLabel(row, kind) })"
              >{{ actionLabel(row, kind) }}</UButton
            >
          </template>
        </div>
      </li>
    </ul>
    <ul v-else class="divide-y divide-hairline/80 text-sm">
      <li
        v-for="row in sortedOrganisations.slice(0, limit)"
        :key="row.id"
        class="list-row-virtual flex flex-wrap items-center justify-between gap-2 py-4"
      >
        <div class="flex min-w-0 items-start gap-3">
          <UCheckbox
            class="mt-0.5 shrink-0"
            :model-value="selectedOrgSet.has(row.id)"
            :disabled="busy"
            :aria-label="row.name + ' auswählen'"
            @update:model-value="toggleOrgSelect(row.id, $event === true)"
          />
          <div class="grid min-w-0 gap-0.5">
            <span class="font-medium wrap-anywhere">{{ row.name }}</span>
            <span class="font-mono text-xs text-muted-foreground break-all">{{ row.id }}</span>
          </div>
        </div>
        <div class="flex flex-wrap items-center gap-2">
          <span class="text-muted-foreground">{{ row.time_zone }}</span>
          <UButton
            type="button"
            size="sm"
            square
            color="neutral"
            variant="ghost"
            :icon="copiedId === row.id ? 'i-lucide-check' : 'i-lucide-copy'"
            class="min-h-0 size-9 rounded-full"
            :aria-label="'Organisations-ID kopieren · ' + row.name"
            @click="copyId(row.id)"
          />
        </div>
      </li>
    </ul>
    <template v-if="visibleCount() > limit">
      <p class="text-xs text-muted-foreground tabular-nums">
        {{ Math.min(limit, visibleCount()) }} von {{ visibleCount() }} angezeigt
      </p>
      <InfiniteSentinel :key="tab + ':' + limit" @visible="emit('loadMore')" />
    </template>
    <UModal
      v-if="confirmBulk"
      :open="!!confirmBulk"
      :title="confirmBulk === 'activate' ? 'Ausgewählte Konten aktivieren' : 'Ausgewählte Konten sperren'"
      :description="`${selectedIds.length} ausgewählte Konten.`"
      @update:open="!$event && (confirmBulk = null)"
    >
      <template #body>
        <p class="text-sm text-muted-foreground">
          {{
            confirmBulk === 'activate'
              ? 'Die ausgewählten gesperrten Akademiekonten werden wieder aktiviert.'
              : 'Die ausgewählten aktiven Akademiekonten werden gesperrt.'
          }}
        </p>
      </template>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <UButton color="neutral" variant="outline" class="rounded-full" @click="confirmBulk = null"
            >Abbrechen</UButton
          >
          <UButton
            :color="confirmBulk === 'activate' ? 'primary' : 'error'"
            variant="solid"
            class="rounded-full"
            :disabled="busy"
            @click="runBulkAction"
          >
            {{ confirmBulk === 'activate' ? 'Aktivieren bestätigen' : 'Sperren bestätigen' }}
          </UButton>
        </div>
      </template>
    </UModal>
  </UCard>
</template>
