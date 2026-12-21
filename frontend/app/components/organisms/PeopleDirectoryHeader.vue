<script setup lang="ts">
import { RefreshCw } from 'lucide-vue-next'
import SearchField from '~/components/atoms/SearchField.vue'
import Button from '~/components/ui/Button.vue'

defineProps<{
  accounts: boolean
  feedback: boolean
  loading: boolean
  failure: boolean
  offset: number
  rowCount: number
  total: number
  peopleLimit: number
  blocked: boolean
  canManage: boolean
  canInvite: boolean
  inviteOpen: boolean
  showMailCheck: boolean
  showCompanyLink: boolean
  inspect: boolean
  hasReadiness: boolean
}>()

const search = defineModel<string>('search', { required: true })

defineEmits<{
  refresh: []
  'change-view': []
  'toggle-invite': []
}>()
</script>

<template>
  <header class="space-y-4 border-b p-5">
    <div class="flex items-center justify-between gap-3">
      <div>
        <h2 class="text-lg font-semibold">
          {{
            accounts
              ? 'Kontoeinrichtung'
              : feedback
                ? 'Dozenten für Unternehmen'
                : 'Personenverzeichnis'
          }}
        </h2>
        <p
          v-if="!loading && !failure && (accounts || !feedback)"
          role="status"
          class="text-sm text-muted-foreground"
        >
          <span v-if="accounts && total">{{ offset + 1 }}–{{ offset + rowCount }} von {{ total }} Konten</span>
          <span v-else>{{ rowCount }} {{ rowCount === 1 ? 'Person' : 'Personen' }}</span>
          <span v-if="rowCount === peopleLimit">
            · Maximal {{ peopleLimit }} Treffer. Bitte grenze die Suche ein.</span
          >
        </p>
      </div>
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
    <Button v-if="canManage" variant="outline" type="button" :disabled="blocked" @click="$emit('change-view')">
      {{ accounts ? 'Zurück zum Personenverzeichnis' : 'Kontoeinrichtung prüfen' }}
    </Button>
    <Button v-if="canInvite" variant="outline" :disabled="blocked" @click="$emit('toggle-invite')">
      {{ inviteOpen ? 'Einladung schließen' : 'Konto einladen' }}
    </Button>
    <slot name="invite" />
    <Button v-if="showMailCheck" variant="outline" as-child>
      <NuxtLink to="/admin/mail?kind=invitation">Zustellung von Einladungen prüfen</NuxtLink>
    </Button>
    <Button v-if="showCompanyLink" variant="outline" as-child>
      <NuxtLink :to="feedback ? '/people?lecturers=booked' : '/people?lecturers=feedback'">{{
        feedback ? 'Gebuchte Lehrkräfte' : 'Lehrkräfte und Bewertungen'
      }}</NuxtLink>
    </Button>
    <SearchField
      v-model="search"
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
    <p v-if="inspect && hasReadiness" class="text-xs text-muted-foreground">
      Der Einladungsstatus zeigt, ob die E-Mail-Adresse seit der Einladung bestätigt wurde. Linkklicks werden
      nicht erfasst.
    </p>
  </header>
</template>
