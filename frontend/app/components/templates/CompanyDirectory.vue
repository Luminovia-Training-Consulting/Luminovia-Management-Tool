<script setup lang="ts">
import { Download } from 'lucide-vue-next'
import { computed, defineAsyncComponent, ref } from 'vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import CompanyListCard from '~/components/organisms/CompanyListCard.vue'
import DetailInspector from '~/components/organisms/DetailInspector.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Dialog from '~/components/ui/Dialog.vue'
import ToggleGroup, { type ToggleGroupChoice } from '~/components/ui/ToggleGroup.vue'
import { useCompanyDirectory } from '~/composables/company/useCompanyDirectory'
import { downloadCsv } from '~/lib/csv-export'

const CompanyEdit = defineAsyncComponent(() => import('~/components/templates/CompanyEdit.vue'))
const CompanyInspectorBody = defineAsyncComponent(
  () => import('~/components/templates/CompanyInspectorBody.vue'),
)
const CompanySelfService = defineAsyncComponent(() => import('~/components/templates/CompanySelfService.vue'))
const CompanyTransfer = defineAsyncComponent(() => import('~/components/templates/CompanyTransfer.vue'))

const {
  session,
  permissions,
  search,
  statusFilter,
  blockedCount,
  selected,
  selectedIds,
  create,
  edit,
  contact,
  notice,
  blocking,
  bulkBusy,
  blockError,
  canView,
  canViewMembers,
  states,
  busy,
  directory,
  detail,
  page,
  filtered,
  contacts,
  members,
  closeEdit,
  saved,
  refreshContacts,
  loadCompanies,
  loadContacts,
  loadMembers,
  toggleCompanyBlock,
  bulkSetArchived,
  toggleSelect,
  selectAllVisible,
  clearSelection,
  setup,
} = useCompanyDirectory()

const confirmBulk = ref<'block' | 'unblock' | null>(null)

const statusItems = computed<ToggleGroupChoice[]>(() => [
  { value: 'all', label: 'Alle' },
  { value: 'active', label: 'Aktiv' },
  { value: 'blocked', label: blockedCount.value > 0 ? `Gesperrt (${blockedCount.value})` : 'Gesperrt' },
])

function onStatusChange(value: unknown) {
  if (value === 'all' || value === 'active' || value === 'blocked') statusFilter.value = value
}

function exportCompaniesCsv() {
  if (!filtered.value.length) return
  downloadCsv(
    'luminovia-unternehmen.csv',
    ['Name', 'Stadt', 'Land', 'Branche', 'Zeitzone', 'Tags', 'Status'],
    filtered.value.map((row) => [
      row.name,
      row.city ?? '',
      row.country ?? '',
      row.industry ?? '',
      row.time_zone ?? '',
      row.tags.join(', '),
      row.archived_at ? 'Gesperrt' : 'Aktiv',
    ]),
  )
}

async function runBulkBlock() {
  const action = confirmBulk.value
  confirmBulk.value = null
  if (!action) return
  await bulkSetArchived(action === 'block')
}
</script>

<template>
  <CompanySelfService v-if="!canView" />
  <div v-else class="flex items-start gap-6">
    <section class="grid min-w-0 flex-1 gap-4" aria-label="Unternehmensverzeichnis">
      <PageHeader
        :level="2"
        accent="mint"
        title="Unternehmen"
        description="Kundenorganisationen durchsuchen, bearbeiten und Kontakte verwalten."
      >
        <template #actions>
          <Button
            variant="outline"
            size="sm"
            shape="pill"
            :disabled="page.loading || !filtered.length"
            @click="exportCompaniesCsv"
          >
            <Download class="size-4" aria-hidden="true" />
            CSV exportieren
          </Button>
        </template>
      </PageHeader>
      <Card accent="mint" class="flex flex-wrap items-center gap-3 rounded-2xl p-4">
        <SearchField
          v-model="search"
          class="min-w-56 flex-1"
          label="Geladene Unternehmen durchsuchen"
          placeholder="Name, Ort oder Branche"
        />
        <ToggleGroup
          :model-value="statusFilter"
          :items="statusItems"
          label="Unternehmensstatus filtern"
          @update:model-value="onStatusChange"
        />
      </Card>
      <CompanyListCard
        :filtered="filtered"
        :total-loaded="page.rows.length"
        :selected-id="selected?.id"
        :selected-ids="selectedIds"
        :selectable="filtered.length > 0"
        :busy="blocking || bulkBusy"
        :loading="page.loading"
        :failure="page.failure"
        :more="page.more"
        @select="selected = $event"
        @toggle-select="toggleSelect"
        @retry="loadCompanies"
        @load-more="loadCompanies"
      >
        <template #header-actions>
          <Alert v-if="notice" tone="success">{{ notice }}</Alert>
          <Alert v-if="blockError" tone="destructive">{{ blockError }}</Alert>
          <div class="flex flex-wrap items-center gap-2">
            <Button v-if="!create" shape="pill" :disabled="page.loading" @click="create = true"
              >Unternehmen anlegen</Button
            >
            <CompanyEdit v-else-if="directory" :ctx="directory" @cancel="closeEdit" @saved="saved" />
            <CompanyTransfer v-if="directory && !create" :ctx="directory" @changed="saved" />
          </div>
          <div
            v-if="filtered.length && !create"
            class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
            role="region"
            aria-label="Sammelaktionen für Unternehmen"
          >
            <span class="font-medium tabular-nums">{{ selectedIds.length }} ausgewählt</span>
            <Button
              size="sm"
              variant="outline"
              shape="pill"
              :disabled="blocking || bulkBusy || selectedIds.length === filtered.length"
              @click="selectAllVisible"
            >
              Alle auswählen
            </Button>
            <Button
              v-if="selectedIds.length"
              size="sm"
              variant="ghost"
              shape="pill"
              :disabled="blocking || bulkBusy"
              @click="clearSelection"
            >
              Auswahl aufheben
            </Button>
            <template v-if="selectedIds.length">
              <Button
                size="sm"
                variant="outline"
                shape="pill"
                :disabled="blocking || bulkBusy"
                @click="confirmBulk = 'unblock'"
              >
                Ausgewählte entsperren
              </Button>
              <Button
                size="sm"
                variant="destructive"
                shape="pill"
                :disabled="blocking || bulkBusy"
                @click="confirmBulk = 'block'"
              >
                Ausgewählte sperren
              </Button>
            </template>
          </div>
        </template>
      </CompanyListCard>
    </section>
    <DetailInspector
      :open="!!selected"
      :title="selected?.name ?? 'Unternehmen'"
      :description="[selected?.city, selected?.country].filter(Boolean).join(', ')"
      wide
      @update:open="!$event && (selected = undefined)"
    >
      <template v-if="selected" #metadata>
        <Badge :variant="selected.archived_at ? 'destructive' : 'success'">{{
          selected.archived_at ? 'Gesperrt' : 'Aktiv'
        }}</Badge>
        <Badge v-for="tag in selected.tags" :key="tag" variant="outline" class="wrap-anywhere">{{
          tag
        }}</Badge>
      </template>
      <CompanyInspectorBody
        v-if="selected"
        :detail="detail"
        :selected="selected"
        :edit="edit"
        :contact="contact"
        :permissions="permissions"
        :actor="session?.user.id ?? ''"
        :can-view-members="canViewMembers"
        :contacts-state="contacts.props.value"
        :members-state="members.props.value"
        :states="states"
        :busy="busy"
        :blocking="blocking"
        :block-error="blockError"
        @cancel="closeEdit"
        @saved="saved"
        @start-edit="edit = true"
        @toggle-block="toggleCompanyBlock(selected)"
        @refresh-contacts="refreshContacts"
        @load-contacts="loadContacts"
        @edit-contact="contact = $event"
        @load-members="loadMembers"
        @setup="setup"
      />
    </DetailInspector>
    <Dialog
      v-if="confirmBulk"
      :open="!!confirmBulk"
      :title="
        confirmBulk === 'block' ? 'Ausgewählte Unternehmen sperren' : 'Ausgewählte Unternehmen entsperren'
      "
      :description="`${selectedIds.length} ausgewählte Unternehmen.`"
      @update:open="!$event && !bulkBusy && (confirmBulk = null)"
    >
      <p class="text-sm text-muted-foreground">
        {{
          confirmBulk === 'block'
            ? 'Gesperrte Unternehmen bleiben im Verzeichnis sichtbar, sind jedoch für Buchungen und Self-Service deaktiviert.'
            : 'Die ausgewählten gesperrten Unternehmen werden wieder freigegeben.'
        }}
      </p>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <Button variant="outline" shape="pill" :disabled="bulkBusy" @click="confirmBulk = null">
            Abbrechen
          </Button>
          <Button
            :variant="confirmBulk === 'block' ? 'destructive' : 'default'"
            shape="pill"
            :disabled="bulkBusy"
            @click="runBulkBlock"
          >
            {{ confirmBulk === 'block' ? 'Sperren bestätigen' : 'Entsperren bestätigen' }}
          </Button>
        </div>
      </template>
    </Dialog>
  </div>
</template>
