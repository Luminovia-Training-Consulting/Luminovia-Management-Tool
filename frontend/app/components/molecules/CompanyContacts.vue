<script setup lang="ts">
import { Check, Copy } from 'lucide-vue-next'
import { computed, onBeforeUnmount, ref } from 'vue'
import ExportButton from '~/components/atoms/ExportButton.vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import ToggleGroup, { type ToggleGroupChoice } from '~/components/ui/ToggleGroup.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import type { CompanyContact } from '~/lib/company-directory'
import { downloadCsv } from '~/lib/csv-export'

const props = defineProps<{
  rows: CompanyContact[]
  loading: boolean
  more: boolean
  failure?: 'unavailable' | 'denied'
  canDelete?: boolean
  defaultContactId?: string | null
  defaultContactSource?: 'company_default' | 'company_single' | 'none' | null
  canSetDefault?: boolean
  defaultBusy?: boolean
}>()
defineEmits<{
  load: []
  edit: [contact: CompanyContact | null]
  remove: [contact: CompanyContact]
  'set-default': [contact: CompanyContact]
}>()

const search = ref('')
const statusFilter = ref<'active' | 'archived' | 'all'>('all')
const copiedKey = ref('')
let copyTimer: ReturnType<typeof setTimeout> | undefined
onBeforeUnmount(() => clearTimeout(copyTimer))

const statusItems = computed<ToggleGroupChoice[]>(() => {
  const activeCount = props.rows.filter((row) => !row.archived_at).length
  const archivedCount = props.rows.filter((row) => Boolean(row.archived_at)).length
  return [
    { value: 'active', label: `Aktiv (${activeCount})` },
    { value: 'archived', label: `Archiviert (${archivedCount})` },
    { value: 'all', label: `Alle (${props.rows.length})` },
  ]
})

const filteredRows = computed(() => {
  const term = search.value.trim().toLocaleLowerCase('de')
  return props.rows.filter((row) => {
    if (statusFilter.value === 'active' && row.archived_at) return false
    if (statusFilter.value === 'archived' && !row.archived_at) return false
    if (!term) return true
    return [row.name, row.position, row.email, row.phone].some((val) =>
      val?.toLocaleLowerCase('de').includes(term),
    )
  })
})

function onStatusChange(value: unknown) {
  if (value === 'active' || value === 'archived' || value === 'all') statusFilter.value = value
}

async function copyField(key: string, value: string) {
  if (!value) return
  try {
    await navigator.clipboard.writeText(value)
    copiedKey.value = key
    clearTimeout(copyTimer)
    copyTimer = setTimeout(() => {
      if (copiedKey.value === key) copiedKey.value = ''
    }, 2000)
  } catch {
    copiedKey.value = ''
  }
}

function exportContactsCsv() {
  if (!filteredRows.value.length) return
  downloadCsv(
    'luminovia-ansprechpersonen.csv',
    ['Name', 'Position', 'E-Mail', 'Telefon', 'Status'],
    filteredRows.value.map((row) => [
      row.name ?? '',
      row.position ?? '',
      row.email ?? '',
      row.phone ?? '',
      row.archived_at ? 'Archiviert' : 'Aktiv',
    ]),
  )
}
</script>

<template>
  <section class="space-y-3 border-t border-hairline pt-4" aria-label="Ansprechpersonen">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-semibold">Ansprechpersonen</h3>
      <div class="flex flex-wrap items-center gap-2">
        <ExportButton v-if="filteredRows.length" format="csv" :disabled="loading" @click="exportContactsCsv">
          CSV exportieren
        </ExportButton>
        <Button size="sm" variant="outline" shape="pill" :disabled="loading" @click="$emit('edit', null)"
          >Kontakt anlegen</Button
        >
      </div>
    </div>
    <div v-if="rows.length" class="flex flex-wrap items-center gap-2">
      <SearchField
        v-model="search"
        class="w-full sm:min-w-48 sm:flex-1"
        label="Ansprechpersonen durchsuchen"
        placeholder="Name, Position, E-Mail oder Telefon"
      />
      <ToggleGroup
        :model-value="statusFilter"
        :items="statusItems"
        label="Kontaktstatus filtern"
        @update:model-value="onStatusChange"
      />
    </div>
    <ul v-if="filteredRows.length" class="divide-y divide-hairline text-sm">
      <li v-for="row in filteredRows" :key="row.id" class="space-y-1 py-3 wrap-anywhere">
        <p class="flex flex-wrap items-center gap-2 font-medium">
          <span>{{ row.name || 'Ohne Namen' }}</span>
          <Badge
            v-if="defaultContactId === row.id"
            :variant="defaultContactSource === 'company_single' ? 'info' : 'default'"
          >
            Standardkontakt
          </Badge>
          <Badge v-if="row.archived_at" variant="secondary">Archiviert</Badge>
        </p>
        <p v-if="row.position" class="text-muted-foreground">{{ row.position }}</p>
        <div v-if="row.email" class="flex flex-wrap items-center gap-1.5">
          <span>{{ row.email }}</span>
          <Button
            type="button"
            size="icon-sm"
            variant="ghost"
            shape="pill"
            aria-label="E-Mail kopieren"
            @click="copyField('email:' + row.id, row.email)"
          >
            <Check v-if="copiedKey === 'email:' + row.id" class="size-3.5" aria-hidden="true" />
            <Copy v-else class="size-3.5" aria-hidden="true" />
          </Button>
        </div>
        <div v-if="row.phone" class="flex flex-wrap items-center gap-1.5">
          <span>{{ row.phone }}</span>
          <Button
            type="button"
            size="icon-sm"
            variant="ghost"
            shape="pill"
            aria-label="Telefonnummer kopieren"
            @click="copyField('phone:' + row.id, row.phone)"
          >
            <Check v-if="copiedKey === 'phone:' + row.id" class="size-3.5" aria-hidden="true" />
            <Copy v-else class="size-3.5" aria-hidden="true" />
          </Button>
        </div>
        <div class="flex flex-wrap items-center gap-1 pt-1">
          <Button
            v-if="
              canSetDefault &&
              !row.archived_at &&
              (defaultContactId !== row.id || defaultContactSource === 'company_single')
            "
            size="sm"
            variant="outline"
            shape="pill"
            :disabled="loading || defaultBusy"
            @click="$emit('set-default', row)"
            >Als Standardkontakt</Button
          >
          <Button
            size="sm"
            variant="ghost"
            shape="pill"
            :disabled="loading || defaultBusy"
            @click="$emit('edit', row)"
            >Kontakt bearbeiten</Button
          >
          <Button
            v-if="canDelete"
            size="sm"
            variant="ghost"
            shape="pill"
            class="text-danger"
            :disabled="loading || defaultBusy"
            @click="$emit('remove', row)"
            >Kontakt löschen</Button
          >
        </div>
      </li>
    </ul>
    <AsyncState v-if="loading" state="loading" />
    <AsyncState v-else-if="failure" :state="failure" @retry="$emit('load')" />
    <p v-else-if="!rows.length" class="text-sm text-muted-foreground">Keine Ansprechpersonen hinterlegt.</p>
    <p v-else-if="!filteredRows.length" class="text-sm text-muted-foreground">
      Keine Ansprechpersonen für diesen Filter gefunden.
    </p>
    <InfiniteSentinel v-else-if="more" @visible="$emit('load')" />
  </section>
</template>
