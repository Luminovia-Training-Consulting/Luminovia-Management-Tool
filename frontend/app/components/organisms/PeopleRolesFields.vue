<script setup lang="ts">
import AsyncState from '~/components/molecules/AsyncState.vue'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import type { Person } from '~/lib/people-directory'
import { roleNames, type AccountCompany } from '~/lib/people-management'

const fields = defineModel<{ name: string; email: string; role: string; organisation: string }>('fields', {
  required: true,
})
const newName = defineModel<string>('newName', { required: true })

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
  cancel: []
}>()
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
  <div v-else class="grid min-w-0 gap-3 md:grid-cols-3">
    <label>E-Mail-Adresse<Input v-model="fields.email" type="email" required maxlength="254" /></label>
    <label>Anzeigename<Input v-model="fields.name" maxlength="120" /></label>
    <label>
      Rolle
      <Select v-model="fields.role" required>
        <option value="">Bitte auswählen</option>
        <option v-for="role in available" :key="role" :value="role">
          {{ roleNames[role] }}
        </option>
      </Select>
    </label>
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
      <label class="min-w-0">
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
      <label v-if="creating">Name des Unternehmens<Input v-model="newName" required maxlength="200" /></label>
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
  <div class="flex flex-wrap gap-2">
    <Button type="submit" :disabled="disabled">{{ person ? 'Rollen prüfen' : 'Einladung prüfen' }}</Button>
    <Button type="button" variant="outline" :disabled="cancelDisabled" @click="emit('cancel')"
      >Abbrechen</Button
    >
  </div>
</template>
