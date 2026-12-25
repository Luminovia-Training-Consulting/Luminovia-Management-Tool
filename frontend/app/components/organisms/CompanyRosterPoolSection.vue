<script setup lang="ts">
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import type { ActiveCompany } from '~/lib/company-directory'
import type { Roster } from '~/lib/company-roster'
import { fromSelectValue, toSelectValue, type PortalSelectItem } from '~/lib/select-items'

defineProps<{
  company: ActiveCompany
  roster: Roster | undefined
  poolSearch: string
  candidate: string
  candidateItems: readonly PortalSelectItem[]
  filteredMembers: Roster['members']
  filteredCandidates: Roster['candidates']
  selectedMemberIds: readonly string[]
  selectedCandidateIds: readonly string[]
  pending: string
  busy: boolean
  copiedKey: string
}>()

const emit = defineEmits<{
  'update:poolSearch': [value: string]
  'update:candidate': [value: string]
  'update:pending': [value: string]
  reload: []
  exportCsv: []
  exportJson: []
  selectAllMembers: []
  clearMembers: []
  requestBulkRemove: []
  toggleMember: [id: string, checked: boolean]
  copyId: [key: string, id: string]
  assign: [id: string, remove: boolean]
  selectAllCandidates: []
  clearCandidates: []
  toggleCandidate: [id: string, checked: boolean]
  bulkAddPool: []
}>()
</script>

<template>
  <div class="grid min-w-0 gap-3">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-display font-semibold">Lehrkräfte</h3>
      <div class="flex flex-wrap items-center gap-2">
        <UButton
          v-if="roster && filteredMembers.length"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="rounded-full"
          :disabled="busy"
          @click="emit('exportCsv')"
        >
          CSV exportieren
        </UButton>
        <UButton
          v-if="roster && filteredMembers.length"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="rounded-full"
          :disabled="busy"
          @click="emit('exportJson')"
        >
          JSON exportieren
        </UButton>
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="busy"
          @click="emit('reload')"
          >{{ roster ? 'Liste aktualisieren' : 'Lehrkräfte anzeigen' }}</UButton
        >
      </div>
    </div>
    <template v-if="roster">
      <SearchField
        v-if="roster.members.length || roster.candidates.length"
        :model-value="poolSearch"
        label="Pool und Kandidaten durchsuchen"
        placeholder="Name oder Lehrkraft-ID"
        :disabled="busy"
        @update:model-value="emit('update:poolSearch', String($event ?? ''))"
      />
      <div
        v-if="filteredMembers.length"
        class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
        role="region"
        aria-label="Sammelaktionen für Dozentenpool"
      >
        <span class="font-medium tabular-nums">{{ selectedMemberIds.length }} ausgewählt</span>
        <UButton
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy || selectedMemberIds.length === filteredMembers.length"
          @click="emit('selectAllMembers')"
        >
          Alle auswählen
        </UButton>
        <UButton
          v-if="selectedMemberIds.length"
          size="sm"
          color="neutral"
          variant="ghost"
          class="rounded-full"
          :disabled="busy"
          @click="emit('clearMembers')"
        >
          Auswahl aufheben
        </UButton>
        <UButton
          v-if="selectedMemberIds.length"
          size="sm"
          color="error"
          variant="solid"
          class="rounded-full"
          :disabled="busy"
          @click="emit('requestBulkRemove')"
        >
          Auswahl entfernen ({{ selectedMemberIds.length }})
        </UButton>
      </div>
      <AsyncState v-if="!roster.members.length" state="empty" message="Keine zugeordneten Lehrkräfte." />
      <AsyncState
        v-else-if="!filteredMembers.length"
        state="empty"
        message="Keine passenden Lehrkräfte im Pool."
      />
      <ul v-else class="divide-y divide-hairline/80">
        <li
          v-for="row in filteredMembers"
          :key="row.id"
          class="list-row-virtual flex flex-wrap items-center justify-between gap-2 py-2.5 wrap-anywhere"
        >
          <div class="flex flex-wrap items-center gap-2">
            <UCheckbox
              :model-value="selectedMemberIds.includes(row.id)"
              :disabled="busy"
              :aria-label="'Pool-Lehrkraft auswählen: ' + row.display_name"
              @update:model-value="emit('toggleMember', row.id, $event === true)"
            />
            <span class="font-medium">{{ row.display_name }}</span>
            <UBadge color="info" variant="subtle">Im Pool</UBadge>
            <UButton
              type="button"
              size="sm"
              square
              color="neutral"
              variant="ghost"
              :icon="copiedKey === 'pool:' + row.id ? 'i-lucide-check' : 'i-lucide-copy'"
              class="rounded-full"
              aria-label="Lehrkraft-ID kopieren"
              @click="emit('copyId', 'pool:' + row.id, row.id)"
            />
          </div>
          <div v-if="pending === row.id" class="flex flex-wrap items-center gap-2">
            <span class="text-xs text-muted">Zuordnung zu {{ company.name }} aufheben?</span>
            <UButton
              size="sm"
              color="error"
              variant="solid"
              class="rounded-full"
              :disabled="busy"
              @click="emit('assign', row.id, true)"
            >
              Entfernen bestätigen
            </UButton>
            <UButton
              size="sm"
              color="neutral"
              variant="ghost"
              class="rounded-full"
              :disabled="busy"
              @click="emit('update:pending', '')"
              >Abbrechen</UButton
            >
          </div>
          <UButton
            v-else
            size="sm"
            color="neutral"
            variant="ghost"
            class="rounded-full"
            :disabled="busy"
            @click="emit('update:pending', row.id)"
          >
            Zuordnung aufheben
          </UButton>
        </li>
      </ul>
      <div v-if="roster.can_add && roster.candidates.length" class="grid gap-3">
        <div class="grid gap-2">
          <label class="grid gap-1 text-sm font-medium">
            <span>Lehrkraft auswählen</span>
            <USelect
              :model-value="toSelectValue(candidate)"
              :items="[...candidateItems]"
              :disabled="busy"
              @update:model-value="emit('update:candidate', fromSelectValue($event))"
            />
          </label>
          <UButton
            class="justify-self-start rounded-full"
            :disabled="busy || !candidate"
            @click="emit('assign', candidate, false)"
          >
            Zuordnen
          </UButton>
        </div>
        <div
          v-if="filteredCandidates.length > 1"
          class="grid gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 p-3"
        >
          <div class="flex flex-wrap items-center justify-between gap-2 text-xs">
            <span class="font-medium">Mehrere Lehrkräfte gleichzeitig zuordnen</span>
            <div class="flex flex-wrap items-center gap-2">
              <UButton
                size="sm"
                color="neutral"
                variant="outline"
                class="rounded-full"
                :disabled="busy || selectedCandidateIds.length === filteredCandidates.length"
                @click="emit('selectAllCandidates')"
              >
                Alle markieren
              </UButton>
              <UButton
                v-if="selectedCandidateIds.length"
                size="sm"
                color="neutral"
                variant="ghost"
                class="rounded-full"
                :disabled="busy"
                @click="emit('clearCandidates')"
              >
                Auswahl leeren
              </UButton>
            </div>
          </div>
          <ul class="grid max-h-48 gap-1.5 overflow-y-auto text-xs sm:grid-cols-2">
            <li v-for="row in filteredCandidates" :key="'cand-' + row.id">
              <UCheckbox
                :model-value="selectedCandidateIds.includes(row.id)"
                :disabled="busy"
                :aria-label="'Kandidat auswählen: ' + row.display_name"
                @update:model-value="emit('toggleCandidate', row.id, $event === true)"
              >
                <template #label>
                  <span class="wrap-anywhere">{{ row.display_name }}</span>
                </template>
              </UCheckbox>
            </li>
          </ul>
          <UButton
            size="sm"
            class="justify-self-start rounded-full"
            :disabled="busy || !selectedCandidateIds.length"
            @click="emit('bulkAddPool')"
          >
            Auswahl zuordnen ({{ selectedCandidateIds.length }})
          </UButton>
        </div>
      </div>
    </template>
  </div>
</template>
