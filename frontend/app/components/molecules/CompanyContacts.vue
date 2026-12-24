<script setup lang="ts">
import { Check, Copy } from 'lucide-vue-next'
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue'
import ExportButton from '~/components/atoms/ExportButton.vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import ToggleGroup, { type ToggleGroupChoice } from '~/components/ui/ToggleGroup.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import type { CompanyContact } from '~/lib/company-directory'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'

const props = defineProps<{
  rows: CompanyContact[]
  loading: boolean
  more: boolean
  failure?: 'unavailable' | 'denied'
  canDelete?: boolean
  canArchive?: boolean
  defaultContactId?: string | null
  defaultContactSource?: 'company_default' | 'company_single' | 'none' | null
  canSetDefault?: boolean
  defaultBusy?: boolean
}>()
defineEmits<{
  load: []
  edit: [contact: CompanyContact | null]
  remove: [contact: CompanyContact]
  'bulk-archive': [contacts: CompanyContact[]]
  'bulk-delete': [contacts: CompanyContact[]]
  'set-default': [contact: CompanyContact]
}>()

const search = ref('')
const statusFilter = ref<'active' | 'archived' | 'all'>('all')
const selectedIds = shallowRef<string[]>([])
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

watch([search, statusFilter, () => props.rows], () => {
  const allowed = new Set(filteredRows.value.map((row) => row.id))
  const pruned = selectedIds.value.filter((id) => allowed.has(id))
  if (pruned.length !== selectedIds.value.length) selectedIds.value = pruned
})

const selectedRows = computed(() => {
  const idSet = new Set(selectedIds.value)
  return filteredRows.value.filter((row) => idSet.has(row.id))
})
const selectedActiveRows = computed(() => selectedRows.value.filter((row) => !row.archived_at))
const exportRows = computed(() => (selectedRows.value.length ? selectedRows.value : filteredRows.value))

function onStatusChange(value: unknown) {
  if (value === 'active' || value === 'archived' || value === 'all') statusFilter.value = value
}

function toggleSelect(id: string, checked: boolean) {
  if (checked) {
    if (!selectedIds.value.includes(id)) selectedIds.value = [...selectedIds.value, id]
  } else {
    selectedIds.value = selectedIds.value.filter((item) => item !== id)
  }
}

function selectAllVisible() {
  selectedIds.value = filteredRows.value.map((row) => row.id)
}

function clearSelection() {
  selectedIds.value = []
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
  const targets = exportRows.value
  if (!targets.length) return
  downloadCsv(
    'luminovia-ansprechpersonen.csv',
    ['Name', 'Position', 'E-Mail', 'Telefon', 'Status'],
    targets.map((row) => [
      row.name ?? '',
      row.position ?? '',
      row.email ?? '',
      row.phone ?? '',
      row.archived_at ? 'Archiviert' : 'Aktiv',
    ]),
  )
}

function exportContactsJson() {
  const targets = exportRows.value
  if (!targets.length) return
  saveBlob(
    new Blob(
      [
        JSON.stringify(
          {
            exported_at: new Date().toISOString(),
            count: targets.length,
            contacts: targets,
          },
          null,
          2,
        ),
      ],
      { type: 'application/json' },
    ),
    'luminovia-ansprechpersonen.json',
  )
}
</script>

<template>
  <section class="space-y-3 border-t border-hairline pt-4" aria-label="Ansprechpersonen">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-semibold">Ansprechpersonen</h3>
      <div class="flex flex-wrap items-center gap-2">
        <ExportButton v-if="filteredRows.length" format="csv" :disabled="loading" @click="exportContactsCsv">
          CSV exportieren{{ selectedRows.length ? ` (${selectedRows.length})` : '' }}
        </ExportButton>
        <ExportButton
          v-if="filteredRows.length"
          format="json"
          :disabled="loading"
          @click="exportContactsJson"
        >
          JSON exportieren{{ selectedRows.length ? ` (${selectedRows.length})` : '' }}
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
    <div
      v-if="filteredRows.length"
      class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
      role="region"
      aria-label="Sammelaktionen für Ansprechpersonen"
    >
      <span class="font-medium tabular-nums">{{ selectedRows.length }} ausgewählt</span>
      <Button
        size="sm"
        variant="outline"
        shape="pill"
        :disabled="loading || defaultBusy || selectedRows.length === filteredRows.length"
        @click="selectAllVisible"
      >
        Alle auswählen
      </Button>
      <Button
        v-if="selectedRows.length"
        size="sm"
        variant="ghost"
        shape="pill"
        :disabled="loading || defaultBusy"
        @click="clearSelection"
      >
        Auswahl aufheben
      </Button>
      <Button
        v-if="canArchive && selectedActiveRows.length"
        size="sm"
        variant="outline"
        shape="pill"
        :disabled="loading || defaultBusy"
        @click="$emit('bulk-archive', selectedActiveRows)"
      >
        Archivieren ({{ selectedActiveRows.length }})
      </Button>
      <Button
        v-if="canDelete && selectedRows.length"
        size="sm"
        variant="destructive"
        shape="pill"
        :disabled="loading || defaultBusy"
        @click="$emit('bulk-delete', selectedRows)"
      >
        Löschen ({{ selectedRows.length }})
      </Button>
    </div>
    <ul v-if="filteredRows.length" class="divide-y divide-hairline text-sm">
      <li v-for="row in filteredRows" :key="row.id" class="space-y-1 py-3 wrap-anywhere">
        <div class="flex items-start gap-2">
          <Checkbox
            class="mt-0.5 shrink-0"
            :model-value="selectedIds.includes(row.id)"
            :disabled="loading || defaultBusy"
            :aria-label="(row.name || 'Ohne Namen') + ' auswählen'"
            @update:model-value="toggleSelect(row.id, Boolean($event))"
          />
          <div class="min-w-0 flex-1 space-y-1">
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
          </div>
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
