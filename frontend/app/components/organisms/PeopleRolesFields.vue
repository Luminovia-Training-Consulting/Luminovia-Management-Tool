<script setup lang="ts">
import { RefreshCw } from 'lucide-vue-next'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import ToggleGroup, { type ToggleGroupChoice } from '~/components/ui/ToggleGroup.vue'
import type { Person } from '~/lib/people-directory'
import { roleNames, type AccountCompany } from '~/lib/people-management'

const fields = defineModel<{ name: string; email: string; role: string; organisation: string }>('fields', {
  required: true,
})
const newName = defineModel<string>('newName', { required: true })
const mode = defineModel<'invite' | 'create'>('mode', { default: 'invite' })
const password = defineModel<string>('password', { default: '' })

defineProps<{
  person?: Person
  available: string[]
  selected: string[]
  needsCompany: boolean
  manageLinks: boolean
  creating: boolean
  canManageOrgs: boolean
  companyFailed: boolean
  companies?: AccountCompany[]
  linked: string[]
  disabled: boolean
  cancelDisabled?: boolean
}>()

const emit = defineEmits<{
  toggle: [role: string]
  retry: []
  confirmLink: [id: string, remove: boolean]
  regeneratePassword: []
  cancel: []
}>()

const modeItems: readonly ToggleGroupChoice[] = [
  { value: 'invite', label: 'Einladung per E-Mail senden' },
  { value: 'create', label: 'Konto direkt erstellen & Zugangs-E-Mail senden' },
]

function onModeChange(value: unknown) {
  if (value === 'invite' || value === 'create') mode.value = value
}
</script>

<template>
  <div v-if="person" class="flex flex-wrap gap-2">
    <Button
      v-for="role in available"
      :key="role"
      :variant="selected.includes(role) ? 'default' : 'outline'"
      :aria-pressed="selected.includes(role)"
      @click="emit('toggle', role)"
      >{{ roleNames[role] }}</Button
    >
    <p v-for="role in selected.filter((key) => !available.includes(key))" :key="role">
      {{ roleNames[role] }} (fest)
    </p>
  </div>
  <div v-else class="grid min-w-0 gap-3">
    <ToggleGroup
      :model-value="mode"
      :items="modeItems"
      label="Zugangsart wählen"
      class="flex-wrap"
      @update:model-value="onModeChange"
    />
    <div class="grid min-w-0 gap-3 md:grid-cols-3">
      <label class="grid gap-1 font-medium"
        >E-Mail-Adresse<Input v-model="fields.email" type="email" required maxlength="254"
      /></label>
      <label class="grid gap-1 font-medium"
        >Anzeigename<Input v-model="fields.name" maxlength="120" :required="mode === 'create'"
      /></label>
      <label class="grid gap-1 font-medium">
        Rolle
        <Select v-model="fields.role" required>
          <option value="">Bitte auswählen</option>
          <option v-for="role in available" :key="role" :value="role">
            {{ roleNames[role] }}
          </option>
        </Select>
      </label>
    </div>
    <div v-if="mode === 'create'" class="grid gap-1.5">
      <label class="grid gap-1 font-medium">
        Temporäres Startpasswort
        <div class="flex items-center gap-2">
          <Input
            v-model="password"
            type="password"
            autocomplete="new-password"
            required
            maxlength="128"
            class="min-w-0 flex-1"
          />
          <Button type="button" variant="outline" size="sm" shape="pill" @click="emit('regeneratePassword')">
            <RefreshCw class="size-3.5" aria-hidden="true" />
            Neu erzeugen
          </Button>
        </div>
      </label>
      <p class="text-xs text-muted-foreground">
        Mind. 8 Zeichen mit Groß-/Kleinbuchstaben, Ziffer und Sonderzeichen. Nach der Erstellung wird
        automatisch eine Zugangs-E-Mail zum Setzen des eigenen Passworts versendet.
      </p>
    </div>
  </div>
  <template v-if="needsCompany || manageLinks">
    <AsyncState v-if="companyFailed" state="unavailable" @retry="emit('retry')" />
    <AsyncState v-else-if="!companies" state="loading" />
    <template v-else>
      <div
        v-for="item in companies.filter((item) => linked.includes(item.id))"
        :key="item.id"
        class="flex flex-wrap items-center gap-2"
      >
        <span>{{ item.name }}</span>
        <Button variant="outline" size="sm" @click="emit('confirmLink', item.id, true)"
          >Zuordnung aufheben</Button
        >
      </div>
      <label class="grid min-w-0 gap-1 font-medium">
        Unternehmen
        <Select v-model="fields.organisation" class="min-w-0" :required="needsCompany">
          <option value="">Bitte auswählen</option>
          <option v-if="!person && canManageOrgs" value="new">Neues Unternehmen anlegen</option>
          <option
            v-for="item in companies.filter((item) => !linked.includes(item.id))"
            :key="item.id"
            :value="item.id"
          >
            {{ item.name }}
          </option>
        </Select>
      </label>
      <label v-if="creating" class="grid gap-1 font-medium"
        >Name des Unternehmens<Input v-model="newName" required maxlength="200"
      /></label>
      <Button
        v-if="manageLinks"
        class="justify-self-start"
        variant="outline"
        :disabled="!fields.organisation"
        @click="emit('confirmLink', fields.organisation, false)"
        >Unternehmen zuordnen</Button
      >
    </template>
  </template>
  <div class="flex flex-wrap justify-end gap-2">
    <Button type="button" variant="outline" shape="pill" :disabled="cancelDisabled" @click="emit('cancel')"
      >Abbrechen</Button
    >
    <Button type="submit" shape="pill" :disabled="disabled">{{
      person ? 'Rollen prüfen' : mode === 'create' ? 'Konto prüfen' : 'Einladung prüfen'
    }}</Button>
  </div>
</template>
