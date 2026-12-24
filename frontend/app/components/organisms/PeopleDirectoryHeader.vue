<script setup lang="ts">
import {
  Ban,
  Building2,
  Download,
  MailCheck,
  RefreshCw,
  UserPlus,
  UserRoundCog,
  UsersRound,
} from 'lucide-vue-next'
import { computed, useId } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import ActiveFilterChips, { type ActiveFilterChip } from '~/components/molecules/ActiveFilterChips.vue'
import Button from '~/components/ui/Button.vue'
import Label from '~/components/ui/Label.vue'
import Select from '~/components/ui/Select.vue'
import ToggleGroup, { type ToggleGroupChoice } from '~/components/ui/ToggleGroup.vue'
import { roleNames } from '~/lib/people-management'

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
        <span class="grid size-11 shrink-0 place-items-center rounded-2xl bg-tone/15 text-tone"
          ><UserRoundCog v-if="accounts" class="size-5" aria-hidden="true" /><UsersRound
            v-else
            class="size-5"
            aria-hidden="true"
        /></span>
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
        <Button
          v-if="showExport"
          variant="outline"
          shape="pill"
          size="sm"
          type="button"
          :disabled="loading || blocked || exportDisabled"
          @click="$emit('export-csv')"
        >
          <Download aria-hidden="true" />
          {{ selectedCount ? `CSV exportieren (${selectedCount})` : 'CSV exportieren' }}
        </Button>
        <Button
          v-if="showExport"
          variant="outline"
          shape="pill"
          size="sm"
          type="button"
          :disabled="loading || blocked || exportDisabled"
          @click="$emit('export-json')"
        >
          <Download aria-hidden="true" />
          {{ selectedCount ? `JSON exportieren (${selectedCount})` : 'JSON exportieren' }}
        </Button>
        <Button
          v-if="canManage"
          variant="tinted"
          shape="pill"
          size="sm"
          type="button"
          :disabled="blocked"
          @click="$emit('change-view')"
        >
          <UsersRound v-if="accounts" aria-hidden="true" /><UserRoundCog v-else aria-hidden="true" />
          {{ accounts ? 'Personenverzeichnis' : 'Kontoeinrichtung prüfen' }}
        </Button>
        <Button v-if="canInvite" size="sm" shape="pill" :disabled="blocked" @click="$emit('toggle-invite')">
          <UserPlus aria-hidden="true" />
          Konto einladen
        </Button>
        <Button
          size="icon-sm"
          shape="pill"
          variant="outline"
          aria-label="Personen aktualisieren"
          :disabled="loading || blocked"
          @click="$emit('refresh')"
        >
          <RefreshCw aria-hidden="true" />
        </Button>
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
          <Label :for="`${filterId}-sort`" class="text-xs text-muted-foreground">Sortierung</Label>
          <Select :id="`${filterId}-sort`" v-model="sortBy" :disabled="blocked">
            <option value="name_asc">Name A–Z</option>
            <option value="name_desc">Name Z–A</option>
            <option v-if="accounts" value="recent_signin">Zuletzt aktiv</option>
            <option v-if="accounts" value="role_asc">Rolle A–Z</option>
          </Select>
        </div>
        <div v-if="accounts" class="grid w-full gap-1 sm:w-48">
          <Label :for="`${filterId}-role`" class="text-xs text-muted-foreground">Rolle</Label>
          <Select :id="`${filterId}-role`" v-model="roleFilter" :disabled="blocked">
            <option value="">Alle Rollen</option>
            <option v-for="[roleKey, roleLabel] in roleOptions" :key="roleKey" :value="roleKey">
              {{ roleLabel }}
            </option>
          </Select>
        </div>
        <div v-else-if="topicOptions?.length" class="grid w-full gap-1 sm:w-48">
          <Label :for="`${filterId}-topic`" class="text-xs text-muted-foreground">Thema</Label>
          <Select :id="`${filterId}-topic`" v-model="topicFilter" :disabled="blocked">
            <option value="">Alle Themen</option>
            <option v-for="topic in topicOptions" :key="topic.id" :value="topic.id">{{ topic.label }}</option>
          </Select>
        </div>
        <Button
          v-if="!accounts && canManage && !feedback"
          variant="accent"
          shape="pill"
          size="sm"
          type="button"
          :disabled="blocked"
          @click="$emit('open-blocked')"
        >
          <Ban class="size-4" aria-hidden="true" />
          Gesperrte Konten
        </Button>
      </div>
      <div v-if="accounts" class="flex flex-wrap items-end gap-x-5 gap-y-3">
        <div class="grid gap-1">
          <span class="text-xs font-medium text-muted-foreground">Kontostatus</span>
          <ToggleGroup
            :model-value="statusFilter"
            :items="statusItems"
            label="Kontostatus filtern"
            :disabled="blocked"
            @update:model-value="onStatusChange"
          />
        </div>
        <div class="grid gap-1">
          <span class="text-xs font-medium text-muted-foreground">E-Mail-Bestätigung</span>
          <ToggleGroup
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
      <Button v-if="showMailCheck" variant="outline" shape="pill" size="sm" as-child>
        <NuxtLink to="/admin/mail?kind=invitation"
          ><MailCheck aria-hidden="true" />Zustellung von Einladungen prüfen</NuxtLink
        >
      </Button>
      <Button v-if="showCompanyLink" variant="outline" shape="pill" size="sm" as-child>
        <NuxtLink :to="feedback ? '/people?lecturers=booked' : '/people?lecturers=feedback'"
          ><Building2 aria-hidden="true" />{{
            feedback ? 'Gebuchte Lehrkräfte' : 'Lehrkräfte und Bewertungen'
          }}</NuxtLink
        >
      </Button>
    </div>
    <p v-if="inspect && hasReadiness" class="text-xs text-muted-foreground">
      Der Einladungsstatus zeigt, ob die E-Mail-Adresse seit der Einladung bestätigt wurde. Linkklicks werden
      nicht erfasst.
    </p>
  </header>
</template>
