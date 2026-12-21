<script setup lang="ts">
import { academyLabels } from '~/lib/academy-admin'
import type { AcademyAdministration, AcademyManagedAccount } from '~/lib/academy-schema'
import Button from '~/components/ui/Button.vue'
import Badge from '~/components/ui/Badge.vue'
import Card from '~/components/ui/Card.vue'
import SearchField from '~/components/atoms/SearchField.vue'

const props = defineProps<{
  tab: 'accounts' | 'organisations'
  query: string
  limit: number
  writable: boolean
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
}>()

const counts = (key: 'accounts' | 'organisations') =>
  key === 'accounts' ? props.totalAccounts : props.totalOrganisations
const visibleCount = () => (props.tab === 'accounts' ? props.accounts.length : props.organisations.length)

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
  <Card class="grid min-w-0 gap-4">
    <div class="flex flex-wrap gap-2">
      <Button
        v-for="key in ['accounts', 'organisations'] as const"
        :key="key"
        :aria-pressed="tab === key"
        :variant="tab === key ? 'secondary' : 'ghost'"
        @click="emit('update:tab', key)"
        >{{ key === 'accounts' ? 'Akademiekonten' : 'Organisationen' }} · {{ counts(key) }}</Button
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
      <Button v-if="writable && tab === 'accounts'" @click="emit('openCreate', 'account')"
        >Konto anlegen</Button
      >
      <Button v-if="writable && tab === 'organisations'" @click="emit('openCreate', 'organisation')"
        >Organisation anlegen</Button
      >
    </div>
    <p v-if="!visibleCount()" class="text-sm text-muted-foreground">Keine passenden Einträge.</p>
    <ul v-else-if="tab === 'accounts'" class="divide-y text-sm">
      <li
        v-for="row in accounts.slice(0, limit)"
        :key="row.id"
        class="flex flex-wrap items-center justify-between gap-3 py-4"
      >
        <div class="min-w-0">
          <h2 class="break-words font-medium">{{ row.display_name }}</h2>
          <p class="mt-1 flex flex-wrap items-center gap-2 text-muted-foreground">
            {{ academyLabels[row.role] }}
            <Badge>{{
              !row.active ? 'Inaktiv' : row.confirmed ? 'Bestätigt' : 'Bestätigung ausstehend'
            }}</Badge>
          </p>
        </div>
        <div class="flex flex-wrap gap-2">
          <Button
            v-if="canCreateManagement"
            size="sm"
            variant="outline"
            :aria-label="'Rollen · ' + row.display_name"
            @click="emit('openAccount', { kind: 'roles', row, title: 'Rollen verwalten' })"
            >Rollen</Button
          >
          <template v-if="writable && row.id !== currentUserId">
            <Button
              v-for="kind in (['active', 'management'] as const).filter((k) =>
                k === 'active' ? row.can_set_active : row.can_set_management,
              )"
              :key="kind"
              size="sm"
              variant="outline"
              :aria-label="actionLabel(row, kind) + ' · ' + row.display_name"
              @click="emit('openAccount', { kind, row, title: actionLabel(row, kind) })"
              >{{ actionLabel(row, kind) }}</Button
            >
          </template>
        </div>
      </li>
    </ul>
    <ul v-else class="divide-y text-sm">
      <li
        v-for="row in organisations.slice(0, limit)"
        :key="row.id"
        class="flex flex-wrap justify-between gap-2 py-4"
      >
        <span class="break-words font-medium">{{ row.name }}</span><span class="text-muted-foreground">{{
          row.time_zone
        }}</span>
      </li>
    </ul>
    <Button v-if="visibleCount() > limit" variant="outline" @click="emit('loadMore')"
      >Weitere anzeigen</Button
    >
  </Card>
</template>
