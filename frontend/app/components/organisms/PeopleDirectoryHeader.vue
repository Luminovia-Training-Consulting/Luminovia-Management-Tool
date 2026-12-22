<script setup lang="ts">
import { Ban, RefreshCw } from 'lucide-vue-next'
import { computed } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import Button from '~/components/ui/Button.vue'
import ToggleGroup, { type ToggleGroupChoice } from '~/components/ui/ToggleGroup.vue'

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
  canManage: boolean
  canInvite: boolean
  inviteOpen: boolean
  showMailCheck: boolean
  showCompanyLink: boolean
  inspect: boolean
  hasReadiness: boolean
}>()

const search = defineModel<string>('search', { required: true })
const statusFilter = defineModel<'all' | 'active' | 'blocked'>('statusFilter', { default: 'all' })

defineEmits<{
  refresh: []
  'change-view': []
  'toggle-invite': []
  'open-blocked': []
}>()

const statusItems = computed<ToggleGroupChoice[]>(() => [
  { value: 'all', label: 'Alle' },
  { value: 'active', label: 'Aktiv' },
  { value: 'blocked', label: props.blockedCount > 0 ? `Gesperrt (${props.blockedCount})` : 'Gesperrt' },
])

function onStatusChange(value: unknown) {
  if (value === 'all' || value === 'active' || value === 'blocked') statusFilter.value = value
}
</script>

<template>
  <header class="space-y-3 border-b p-5">
    <div class="flex flex-wrap items-start justify-between gap-3">
      <div class="min-w-0 space-y-0.5">
        <h2 class="text-lg font-semibold">
          {{ accounts ? 'Benutzeraccounts' : feedback ? 'Dozenten für Unternehmen' : 'Personenverzeichnis' }}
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
      <div class="flex flex-wrap items-center gap-2">
        <Button
          v-if="canManage"
          variant="outline"
          size="sm"
          type="button"
          :disabled="blocked"
          @click="$emit('change-view')"
        >
          {{ accounts ? 'Personenverzeichnis' : 'Kontoeinrichtung prüfen' }}
        </Button>
        <Button v-if="canInvite" size="sm" :disabled="blocked" @click="$emit('toggle-invite')">
          {{ inviteOpen ? 'Einladung schließen' : 'Konto einladen' }}
        </Button>
        <Button
          size="icon"
          variant="ghost"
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
        class="min-w-56 flex-1"
        maxlength="100"
        label="Personen suchen"
        :placeholder="
          accounts ? 'Name oder Benutzer-ID suchen' : feedback ? 'Name suchen' : 'Name oder Profiltext suchen'
        "
        :disabled="blocked"
      />
      <ToggleGroup
        v-if="accounts"
        :model-value="statusFilter"
        :items="statusItems"
        label="Kontostatus filtern"
        :disabled="blocked"
        @update:model-value="onStatusChange"
      />
      <Button
        v-else-if="canManage && !feedback"
        variant="outline"
        size="sm"
        type="button"
        :disabled="blocked"
        @click="$emit('open-blocked')"
      >
        <Ban class="size-4" aria-hidden="true" />
        Gesperrte Konten
      </Button>
    </div>
    <div v-if="showMailCheck || showCompanyLink" class="flex flex-wrap items-center gap-2">
      <Button v-if="showMailCheck" variant="ghost" size="sm" as-child>
        <NuxtLink to="/admin/mail?kind=invitation">Zustellung von Einladungen prüfen</NuxtLink>
      </Button>
      <Button v-if="showCompanyLink" variant="ghost" size="sm" as-child>
        <NuxtLink :to="feedback ? '/people?lecturers=booked' : '/people?lecturers=feedback'">{{
          feedback ? 'Gebuchte Lehrkräfte' : 'Lehrkräfte und Bewertungen'
        }}</NuxtLink>
      </Button>
    </div>
    <p v-if="inspect && hasReadiness" class="text-xs text-muted-foreground">
      Der Einladungsstatus zeigt, ob die E-Mail-Adresse seit der Einladung bestätigt wurde. Linkklicks werden
      nicht erfasst.
    </p>
  </header>
</template>
