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
import { computed } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import Button from '~/components/ui/Button.vue'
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
  blocked: boolean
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

const roleOptions = computed(() => Object.entries(roleNames))

defineEmits<{
  refresh: []
  'change-view': []
  'toggle-invite': []
  'open-blocked': []
  'export-csv': []
  'export-json': []
}>()

const statusItems = computed<ToggleGroupChoice[]>(() => [
  { value: 'all', label: 'Alle' },
  { value: 'active', label: 'Aktiv' },
  { value: 'blocked', label: props.blockedCount > 0 ? `Gesperrt (${props.blockedCount})` : 'Gesperrt' },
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

function onStatusChange(value: unknown) {
  if (value === 'all' || value === 'active' || value === 'blocked') statusFilter.value = value
}

function onConfirmationChange(value: unknown) {
  if (value === 'all' || value === 'confirmed' || value === 'pending' || value === 'failed') {
    confirmationFilter.value = value
  }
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
            class="text-sm text-muted-foreground"
          >
            <span v-if="accounts && total"
              >{{ offset + 1 }}–{{ offset + rowCount }} von {{ total }} Konten</span
            >
            <span v-else>{{ rowCount }} {{ rowCount === 1 ? 'Person' : 'Personen' }}</span>
            <span v-if="rowCount === peopleLimit">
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
    <div class="flex flex-wrap items-center gap-3">
      <SearchField
        v-model="search"
        class="w-full sm:min-w-56 sm:flex-1"
        maxlength="100"
        label="Personen suchen"
        :placeholder="
          accounts ? 'Name oder Benutzer-ID suchen' : feedback ? 'Name suchen' : 'Name oder Profiltext suchen'
        "
        :disabled="blocked"
      />
      <Select v-model="sortBy" class="w-full sm:w-44" aria-label="Sortierung" :disabled="blocked">
        <option value="name_asc">Name A–Z</option>
        <option value="name_desc">Name Z–A</option>
        <option v-if="accounts" value="recent_signin">Zuletzt aktiv</option>
        <option v-if="accounts" value="role_asc">Rolle A–Z</option>
      </Select>
      <Select
        v-if="accounts"
        v-model="roleFilter"
        class="w-full sm:w-48"
        aria-label="Nach Rolle filtern"
        :disabled="blocked"
      >
        <option value="">Alle Rollen</option>
        <option v-for="[roleKey, roleLabel] in roleOptions" :key="roleKey" :value="roleKey">
          {{ roleLabel }}
        </option>
      </Select>
      <ToggleGroup
        v-if="accounts"
        :model-value="statusFilter"
        :items="statusItems"
        label="Kontostatus filtern"
        :disabled="blocked"
        @update:model-value="onStatusChange"
      />
      <Select
        v-else-if="topicOptions?.length"
        v-model="topicFilter"
        class="w-full sm:w-48"
        aria-label="Nach Thema filtern"
        :disabled="blocked"
      >
        <option value="">Alle Themen</option>
        <option v-for="topic in topicOptions" :key="topic.id" :value="topic.id">{{ topic.label }}</option>
      </Select>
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
    <div v-if="accounts" class="flex flex-wrap items-center gap-2">
      <ToggleGroup
        :model-value="confirmationFilter"
        :items="confirmationItems"
        label="E-Mail-Bestätigung filtern"
        class="flex-wrap"
        :disabled="blocked"
        @update:model-value="onConfirmationChange"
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
