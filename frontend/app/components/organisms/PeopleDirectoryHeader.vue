<script setup lang="ts">
import { computed, useId } from 'vue'
import PortalToggleGroup, { type ToggleGroupChoice } from '~/components/atoms/PortalToggleGroup.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import ActiveFilterChips, { type ActiveFilterChip } from '~/components/molecules/ActiveFilterChips.vue'
import { roleNames } from '~/lib/people-management'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'

const props = defineProps<{
  accounts: boolean
  feedback: boolean
  loading: boolean
  failure: boolean
  offset: number
  rowCount: number
  total: number
  peopleLimit: number
  filterActive?: boolean
  allLoaded?: boolean
  blocked: boolean
  activeCount?: number
  blockedCount: number
  confirmedCount?: number
  pendingCount?: number
  failedCount?: number
  canManage: boolean
  canInvite: boolean
  inviteOpen: boolean
  showMailCheck: boolean
  showCompanyLink: boolean
  inspect: boolean
  hasReadiness: boolean
  topicOptions?: { id: string; label: string }[]
  showExport?: boolean
  exportDisabled?: boolean
  selectedCount?: number
}>()

const search = defineModel<string>('search', { required: true })
const topicFilter = defineModel<string>('topicFilter', { default: '' })
const roleFilter = defineModel<string>('roleFilter', { default: '' })
const statusFilter = defineModel<'all' | 'active' | 'blocked'>('statusFilter', { default: 'all' })
const confirmationFilter = defineModel<'all' | 'confirmed' | 'pending' | 'failed'>('confirmationFilter', {
  default: 'all',
})
const sortBy = defineModel<'name_asc' | 'name_desc' | 'recent_signin' | 'role_asc'>('sortBy', {
  default: 'name_asc',
})

const filterId = useId()
const roleOptions = computed(() => Object.entries(roleNames))

const sortItems = computed<PortalSelectItem[]>(() => [
  selectItem('Name A–Z', 'name_asc'),
  selectItem('Name Z–A', 'name_desc'),
  ...(props.accounts
    ? [selectItem('Zuletzt aktiv', 'recent_signin'), selectItem('Rolle A–Z', 'role_asc')]
    : []),
])

const roleItems = computed<PortalSelectItem[]>(() => [
  selectItem('Alle Rollen', ''),
  ...roleOptions.value.map(([roleKey, roleLabel]) => selectItem(roleLabel, roleKey)),
])

const topicItems = computed<PortalSelectItem[]>(() => [
  selectItem('Alle Themen', ''),
  ...(props.topicOptions ?? []).map((topic) => selectItem(topic.label, topic.id)),
])

const emit = defineEmits<{
  refresh: []
  'change-view': []
  'toggle-invite': []
  'open-blocked': []
  'reset-filters': []
  'export-csv': []
  'export-json': []
}>()

const summaryText = computed(() => {
  if (props.accounts) {
    if (props.total === 0) return '0 Konten'
    if (props.filterActive) return `${props.total} ${props.total === 1 ? 'Konto' : 'Konten'}`
    const end = Math.min(props.offset + props.rowCount, props.total)
    const start = props.rowCount > 0 ? props.offset + 1 : 0
    return `${start}–${end} von ${props.total} Konten`
  }
  return `${props.rowCount} ${props.rowCount === 1 ? 'Person' : 'Personen'}`
})

const statusItems = computed<ToggleGroupChoice[]>(() => [
  { value: 'all', label: 'Alle' },
  {
    value: 'active',
    label: props.allLoaded && props.activeCount !== undefined ? `Aktiv (${props.activeCount})` : 'Aktiv',
  },
  {
    value: 'blocked',
    label: props.blockedCount > 0 ? `Gesperrt (${props.blockedCount})` : 'Gesperrt',
  },
])

const confirmationItems = computed<ToggleGroupChoice[]>(() => [
  { value: 'all', label: 'Alle' },
  {
    value: 'confirmed',
    label: props.confirmedCount ? `Bestätigt (${props.confirmedCount})` : 'Bestätigt',
  },
  {
    value: 'pending',
    label: props.pendingCount ? `Bestätigung offen (${props.pendingCount})` : 'Bestätigung offen',
  },
  {
    value: 'failed',
    label: props.failedCount
      ? `Zustellung fehlgeschlagen (${props.failedCount})`
      : 'Zustellung fehlgeschlagen',
  },
])

const statusLabels: Record<'active' | 'blocked', string> = {
  active: 'Aktiv',
  blocked: 'Gesperrt',
}
const confirmationLabels: Record<'confirmed' | 'pending' | 'failed', string> = {
  confirmed: 'Bestätigt',
  pending: 'Bestätigung offen',
  failed: 'Zustellung fehlgeschlagen',
}

const activeChips = computed<ActiveFilterChip[]>(() => {
  const chips: ActiveFilterChip[] = []
  const term = search.value.trim()
  if (term) chips.push({ key: 'search', label: `Suche: ${term}` })
  if (props.accounts) {
    if (statusFilter.value !== 'all') {
      chips.push({ key: 'status', label: `Kontostatus: ${statusLabels[statusFilter.value]}` })
    }
    if (roleFilter.value) {
      chips.push({ key: 'role', label: `Rolle: ${roleNames[roleFilter.value] ?? roleFilter.value}` })
    }
    if (confirmationFilter.value !== 'all') {
      chips.push({
        key: 'confirmation',
        label: `E-Mail: ${confirmationLabels[confirmationFilter.value]}`,
      })
    }
  } else if (topicFilter.value) {
    const label =
      props.topicOptions?.find((option) => option.id === topicFilter.value)?.label ?? topicFilter.value
    chips.push({ key: 'topic', label: `Thema: ${label}` })
  }
  return chips
})

function onSortChange(value: unknown) {
  const next = fromSelectValue(value)
  if (next === 'name_asc' || next === 'name_desc' || next === 'recent_signin' || next === 'role_asc') {
    sortBy.value = next
  }
}

function onStatusChange(value: unknown) {
  if (value === 'all' || value === 'active' || value === 'blocked') statusFilter.value = value
}

function onConfirmationChange(value: unknown) {
  if (value === 'all' || value === 'confirmed' || value === 'pending' || value === 'failed') {
    confirmationFilter.value = value
  }
}

function removeChip(key: string) {
  if (key === 'search') search.value = ''
  else if (key === 'status') statusFilter.value = 'all'
  else if (key === 'role') roleFilter.value = ''
  else if (key === 'confirmation') confirmationFilter.value = 'all'
  else if (key === 'topic') topicFilter.value = ''
}

function resetAllFilters() {
  search.value = ''
  emit('reset-filters')
}
</script>

<template>
  <header class="space-y-4 border-b p-5 surface-hero tone-mint">
    <div class="flex flex-wrap items-start justify-between gap-3">
      <div class="flex min-w-0 items-start gap-3">
        <span class="grid size-11 shrink-0 place-items-center rounded-2xl bg-tone/15 text-tone">
          <UIcon
            :name="accounts ? 'i-lucide-user-round-cog' : 'i-lucide-users-round'"
            class="size-5"
            aria-hidden="true"
          />
        </span>
        <div class="min-w-0 space-y-0.5">
          <h2 class="font-display text-xl font-semibold tracking-tight">
            {{
              accounts ? 'Benutzeraccounts' : feedback ? 'Dozenten für Unternehmen' : 'Personenverzeichnis'
            }}
          </h2>
          <p
            v-if="!loading && !failure && (accounts || !feedback)"
            role="status"
            class="text-sm text-muted-foreground tabular-nums"
          >
            <span>{{ summaryText }}</span>
            <span v-if="!accounts && rowCount === peopleLimit">
              · Maximal {{ peopleLimit }} Treffer. Bitte grenze die Suche ein.</span
            >
          </p>
        </div>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <UButton
          v-if="showExport"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="rounded-full"
          type="button"
          :disabled="loading || blocked || exportDisabled"
          @click="$emit('export-csv')"
          >{{ selectedCount ? `CSV exportieren (${selectedCount})` : 'CSV exportieren' }}</UButton
        >
        <UButton
          v-if="showExport"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="rounded-full"
          type="button"
          :disabled="loading || blocked || exportDisabled"
          @click="$emit('export-json')"
          >{{ selectedCount ? `JSON exportieren (${selectedCount})` : 'JSON exportieren' }}</UButton
        >
        <UButton
          v-if="canManage"
          color="primary"
          variant="soft"
          size="sm"
          :icon="accounts ? 'i-lucide-users-round' : 'i-lucide-user-round-cog'"
          class="rounded-full ring-1 ring-inset ring-primary/25"
          type="button"
          :disabled="blocked"
          @click="$emit('change-view')"
          >{{ accounts ? 'Personenverzeichnis' : 'Kontoeinrichtung prüfen' }}</UButton
        >
        <UButton
          v-if="canInvite"
          type="button"
          color="primary"
          variant="solid"
          size="sm"
          icon="i-lucide-user-plus"
          class="rounded-full"
          :disabled="blocked"
          @click="$emit('toggle-invite')"
          >Konto einladen</UButton
        >
        <UButton
          type="button"
          size="sm"
          square
          color="neutral"
          variant="outline"
          icon="i-lucide-refresh-cw"
          class="size-9 min-h-9 rounded-full"
          aria-label="Personen aktualisieren"
          :disabled="loading || blocked"
          @click="$emit('refresh')"
        />
      </div>
    </div>
    <slot name="invite" />
    <div class="grid gap-3">
      <div class="flex flex-wrap items-end gap-3">
        <SearchField
          v-model="search"
          class="w-full sm:min-w-56 sm:flex-1"
          maxlength="100"
          label="Personen suchen"
          :placeholder="
            accounts
              ? 'Name oder Benutzer-ID suchen'
              : feedback
                ? 'Name suchen'
                : 'Name oder Profiltext suchen'
          "
          :disabled="blocked"
        />
        <div class="grid w-full gap-1 sm:w-44">
          <label :for="`${filterId}-sort`" class="text-xs font-medium text-muted-foreground"
            >Sortierung</label
          >
          <USelect
            :id="`${filterId}-sort`"
            :model-value="toSelectValue(sortBy)"
            :items="sortItems"
            :disabled="blocked"
            class="w-full"
            @update:model-value="onSortChange"
          />
        </div>
        <div v-if="accounts" class="grid w-full gap-1 sm:w-48">
          <label :for="`${filterId}-role`" class="text-xs font-medium text-muted-foreground">Rolle</label>
          <USelect
            :id="`${filterId}-role`"
            :model-value="toSelectValue(roleFilter)"
            :items="roleItems"
            :disabled="blocked"
            class="w-full"
            @update:model-value="roleFilter = fromSelectValue($event)"
          />
        </div>
        <div v-else-if="topicOptions?.length" class="grid w-full gap-1 sm:w-48">
          <label :for="`${filterId}-topic`" class="text-xs font-medium text-muted-foreground">Thema</label>
          <USelect
            :id="`${filterId}-topic`"
            :model-value="toSelectValue(topicFilter)"
            :items="topicItems"
            :disabled="blocked"
            class="w-full"
            @update:model-value="topicFilter = fromSelectValue($event)"
          />
        </div>
        <UButton
          v-if="!accounts && canManage && !feedback"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-ban"
          class="rounded-full border-calendar-peach/55 bg-calendar-peach/10 text-calendar-peach hover:border-calendar-peach hover:bg-calendar-peach/20"
          type="button"
          :disabled="blocked"
          @click="$emit('open-blocked')"
          >Gesperrte Konten</UButton
        >
      </div>
      <div v-if="accounts" class="flex flex-wrap items-end gap-x-5 gap-y-3">
        <div class="grid gap-1">
          <span class="text-xs font-medium text-muted-foreground">Kontostatus</span>
          <PortalToggleGroup
            :model-value="statusFilter"
            :items="statusItems"
            label="Kontostatus filtern"
            :disabled="blocked"
            @update:model-value="onStatusChange"
          />
        </div>
        <div class="grid gap-1">
          <span class="text-xs font-medium text-muted-foreground">E-Mail-Bestätigung</span>
          <PortalToggleGroup
            :model-value="confirmationFilter"
            :items="confirmationItems"
            label="E-Mail-Bestätigung filtern"
            class="flex-wrap"
            :disabled="blocked"
            @update:model-value="onConfirmationChange"
          />
        </div>
      </div>
      <ActiveFilterChips
        :chips="activeChips"
        :disabled="blocked"
        @remove="removeChip"
        @reset="resetAllFilters"
      />
    </div>
    <div v-if="showMailCheck || showCompanyLink" class="flex flex-wrap items-center gap-2">
      <UButton
        v-if="showMailCheck"
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-mail-check"
        class="rounded-full"
        to="/admin/mail?kind=invitation"
        >Zustellung von Einladungen prüfen</UButton
      >
      <UButton
        v-if="showCompanyLink"
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-building-2"
        class="rounded-full"
        :to="feedback ? '/people?lecturers=booked' : '/people?lecturers=feedback'"
        >{{ feedback ? 'Gebuchte Lehrkräfte' : 'Lehrkräfte und Bewertungen' }}</UButton
      >
    </div>
    <p v-if="inspect && hasReadiness" class="text-xs text-muted-foreground">
      Der Einladungsstatus zeigt, ob die E-Mail-Adresse seit der Einladung bestätigt wurde. Linkklicks werden
      nicht erfasst.
    </p>
  </header>
</template>
