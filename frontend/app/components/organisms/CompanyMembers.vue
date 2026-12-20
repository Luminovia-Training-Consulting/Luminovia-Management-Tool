<script setup lang="ts">
import { Mail, ShieldCheck } from 'lucide-vue-next'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import {
  canCheckCompanySetup,
  type Company,
  type CompanyEmployee,
  type CompanySetup,
} from '~/lib/company-directory'

defineProps<{
  actor: string
  company: Company
  rows: CompanyEmployee[]
  loading: boolean
  more: boolean
  busy: string
  states: Record<string, CompanySetup>
  failure?: 'unavailable' | 'denied'
}>()
defineEmits<{ load: []; setup: [member: CompanyEmployee] }>()
const labels: Record<CompanySetup, string> = {
  eligible: 'Ersteinrichtung offen',
  restricted: 'Für dieses Konto ist kein Einrichtungslink verfügbar.',
  requested: 'Einrichtungslink angefordert. Bitte auch den Spamordner prüfen.',
  denied: 'Keine Berechtigung für dieses Konto.',
  changed: 'Die Zuordnung hat sich geändert. Öffne das Unternehmen erneut.',
  unavailable: 'Anfrage fehlgeschlagen. Prüfe den Kontostatus erneut.',
}
</script>

<template>
  <section class="space-y-3 border-t border-hairline pt-4" aria-label="Mitarbeitendenkonten">
    <h3 class="font-semibold">Mitarbeitendenkonten</h3>
    <ul class="divide-y divide-hairline text-sm">
      <li v-for="member in rows" :key="member.id" class="space-y-2 py-3">
        <div class="flex flex-wrap items-center gap-2">
          <strong class="font-medium wrap-anywhere">{{ member.display_name || 'Firmenkonto' }}</strong>
          <Badge :variant="member.active ? 'success' : 'secondary'">{{
            member.active ? 'Aktiv' : 'Deaktiviert'
          }}</Badge>
        </div>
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
                ? 'Einrichtungslink erneut senden'
                : 'Einrichtung prüfen'
          }}
          <span class="sr-only"> für {{ member.display_name || 'Firmenkonto' }}</span>
        </Button>
      </li>
    </ul>
    <AsyncState v-if="loading" state="loading" />
    <AsyncState v-else-if="failure" :state="failure" @retry="$emit('load')" />
    <p v-else-if="!rows.length" class="text-sm text-muted-foreground">
      Keine Mitarbeitendenkonten verknüpft.
    </p>
    <Button v-else-if="more" variant="outline" class="w-full" :disabled="!!busy" @click="$emit('load')"
      >Weitere Konten laden</Button
    >
  </section>
</template>
