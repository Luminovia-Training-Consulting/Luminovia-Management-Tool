<script setup lang="ts">
import { useRoute } from '#app'
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import { Archive, CheckSquare, Download, FileJson, Plus, Trash2 } from 'lucide-vue-next'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import TemplateRemovalNotices from '~/components/molecules/TemplateRemovalNotices.vue'
import TemplateRow from '~/components/molecules/TemplateRow.vue'
import TemplateDirectoryList from '~/components/organisms/TemplateDirectoryList.vue'
const TemplateDirectoryInspector = defineAsyncComponent(
  () => import('~/components/templates/TemplateDirectoryInspector.vue'),
)
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Input from '~/components/ui/Input.vue'
import {
  useTemplateDirectory,
  type BulkTemplateDeleteItem,
} from '~/composables/templates/useTemplateDirectory'
import { downloadCsv } from '~/lib/csv-export'
import { templateName, type CourseTemplate } from '~/lib/template-library'

const route = useRoute()

const {
  canPlan,
  canManage,
  canBulkManage,
  roles,
  editor,
  search,
  rows,
  more,
  loading,
  listFailure,
  selected,
  pending,
  uncertain,
  reviewing,
  checking,
  saving,
  duplicating,
  acknowledged,
  confirmation,
  plan,
  linked,
  reviewError,
  operationError,
  success,
  accessError,
  retry,
  owners,
  visible,
  listItems,
  canShowActions,
  saved,
  cancelReview,
  select,
  load,
  removable,
  preview,
  confirm,
  execute,
  duplicateTemplate,
  archiveTemplates,
  reviewBulkTemplates,
  confirmBulkTemplates,
} = useTemplateDirectory(() => (typeof route.query.search === 'string' ? route.query.search : ''))

// --- Duplicate template prompt ---
const duplicateTarget = shallowRef<CourseTemplate>()
const duplicateTitle = ref('')
const duplicateError = ref('')

function openDuplicate(row: CourseTemplate) {
  duplicateTarget.value = row
  duplicateTitle.value = `${templateName(row)} (Kopie)`.slice(0, 200)
  duplicateError.value = ''
}

async function submitDuplicate() {
  const target = duplicateTarget.value
  const title = duplicateTitle.value.trim()
  if (!target || duplicating.value) return
  if (!title || title.length > 200) {
    duplicateError.value = 'Bitte einen gültigen Titel (1–200 Zeichen) eingeben.'
    return
  }
  duplicateError.value = ''
  const ok = await duplicateTemplate(target, title)
  if (ok) duplicateTarget.value = undefined
}

// --- CSV export ---
function exportTemplatesCsv() {
  const data = visible.value.map((row) => [
    templateName(row),
    row.owner_organisation_id ? (owners.value.get(row.owner_organisation_id) ?? 'Unternehmen') : 'Plattform',
    row.archived_at ? 'Archiviert' : 'Aktiv',
    row.exam_required ? 'Mit Prüfung' : 'Ohne Prüfung',
    row.id,
  ])
  downloadCsv('luminovia-kursvorlagen.csv', ['Titel', 'Eigentümer', 'Status', 'Prüfung', 'Vorlagen-ID'], data)
}

// --- Multi-select bulk actions (admin & management) ---
const canBulkSelect = computed(() => canBulkManage.value && listItems.value.length > 0)
const bulkMode = ref(false)
const selectedIds = shallowRef<ReadonlySet<string>>(new Set())
const lastSelectedId = ref('')
const bulkDialogOpen = ref(false)
const bulkLoading = ref(false)
const bulkItems = shallowRef<BulkTemplateDeleteItem[]>([])
const bulkAck = ref(false)
const bulkConfirmText = ref('')
const bulkNotice = ref('')

const selectedTemplates = computed(() => listItems.value.filter((item) => selectedIds.value.has(item.row.id)))
const selectedActiveTemplates = computed(() =>
  selectedTemplates.value.filter((item) => !item.row.archived_at).map((item) => item.row),
)
const selectedArchivedTemplates = computed(() =>
  selectedTemplates.value.filter((item) => !!item.row.archived_at).map((item) => item.row),
)
const selectedRemovableTargets = computed(() =>
  selectedTemplates.value.filter((item) => item.removable).map((item) => item.row),
)
const confirmableBulkItems = computed(() =>
  bulkItems.value.filter((item) => item.status === 'pending' && item.plan),
)
const canConfirmBulk = computed(
  () =>
    !bulkLoading.value &&
    !saving.value &&
    confirmableBulkItems.value.length > 0 &&
    bulkAck.value &&
    bulkConfirmText.value.trim() === 'DELETE',
)
const showBulkBar = computed(() => canBulkManage.value && (bulkMode.value || selectedIds.value.size > 0))

watch(bulkMode, (enabled) => {
  if (!enabled) clearSelection()
})
watch(retry, () => {
  selectedIds.value = new Set()
  lastSelectedId.value = ''
})

function canEditTemplate(row: CourseTemplate) {
  if (canPlan.value) return true
  if (!canManage.value) return false
  return Boolean(
    row.owner_organisation_id && (owners.value.size === 0 || owners.value.has(row.owner_organisation_id)),
  )
}

function openEdit(row: CourseTemplate) {
  select(row)
  editor.value = 'edit'
}

function toggleSelect(id: string, shiftKey = false) {
  const next = new Set(selectedIds.value)
  const shouldSelect = !next.has(id)
  if (shiftKey && lastSelectedId.value && lastSelectedId.value !== id) {
    const ordered = listItems.value.map((item) => item.row.id)
    const startIdx = ordered.indexOf(lastSelectedId.value)
    const endIdx = ordered.indexOf(id)
    if (startIdx >= 0 && endIdx >= 0) {
      const [from, to] = startIdx < endIdx ? [startIdx, endIdx] : [endIdx, startIdx]
      for (let i = from; i <= to; i++) {
        const rangeId = ordered[i]
        if (!rangeId) continue
        if (shouldSelect) next.add(rangeId)
        else next.delete(rangeId)
      }
      selectedIds.value = next
      lastSelectedId.value = id
      return
    }
  }
  if (shouldSelect) next.add(id)
  else next.delete(id)
  selectedIds.value = next
  lastSelectedId.value = id
}
function selectAllVisible() {
  selectedIds.value = new Set(listItems.value.map((item) => item.row.id))
}
function clearSelection() {
  selectedIds.value = new Set()
  lastSelectedId.value = ''
}
async function executeBulkArchive(archived: boolean) {
  const targets = archived ? selectedActiveTemplates.value : selectedArchivedTemplates.value
  if (!targets.length || saving.value) return
  const result = await archiveTemplates(targets, archived)
  if (result.updated > 0) {
    selectedIds.value = new Set()
    lastSelectedId.value = ''
    bulkMode.value = false
  }
}
async function openBulkDelete() {
  const targets = selectedRemovableTargets.value
  if (!targets.length || saving.value) return
  bulkDialogOpen.value = true
  bulkLoading.value = true
  bulkAck.value = false
  bulkConfirmText.value = ''
  bulkNotice.value = ''
  bulkItems.value = []
  try {
    bulkItems.value = await reviewBulkTemplates(targets)
  } finally {
    bulkLoading.value = false
  }
}
async function executeBulkDelete() {
  if (!canConfirmBulk.value) return
  const result = await confirmBulkTemplates(bulkItems.value, bulkAck.value, bulkConfirmText.value)
  bulkItems.value = result.items
  if (result.failed === 0) {
    bulkDialogOpen.value = false
    selectedIds.value = new Set()
    lastSelectedId.value = ''
    bulkMode.value = false
  } else {
    bulkNotice.value = `${result.deleted} gelöscht, ${result.failed} fehlgeschlagen.`
  }
}
</script>

<template>
  <div class="flex items-start gap-6">
    <section class="grid min-w-0 flex-1 gap-5" aria-label="Kursvorlagen">
      <PageHeader
        accent="lilac"
        :level="2"
        title="Kursvorlagen"
        description="Vorlagen anlegen, strukturieren und für neue Durchführungen wiederverwenden."
      >
        <template #actions>
          <template v-if="canManage">
            <Button shape="pill" :disabled="saving || reviewing" @click="editor = 'new'">
              <Plus aria-hidden="true" />
              Vorlage anlegen
            </Button>
            <Button variant="outline" shape="pill" as-child>
              <NuxtLink to="/courses/exchange">
                <FileJson aria-hidden="true" />
                JSON-Import / Export
              </NuxtLink>
            </Button>
          </template>
          <Button
            v-if="canBulkSelect"
            :variant="bulkMode ? 'brand' : 'outline'"
            size="sm"
            shape="pill"
            :disabled="saving || reviewing"
            :aria-pressed="bulkMode"
            @click="bulkMode = !bulkMode"
          >
            <CheckSquare aria-hidden="true" />
            Mehrfachauswahl
          </Button>
          <Button
            variant="outline"
            size="sm"
            shape="pill"
            :disabled="!visible.length"
            @click="exportTemplatesCsv"
          >
            <Download aria-hidden="true" />
            CSV-Export
          </Button>
        </template>
      </PageHeader>
      <SearchField
        v-model="search"
        label="Geladene Vorlagen durchsuchen"
        placeholder="Geladene Vorlagen durchsuchen"
      />
      <TemplateRemovalNotices
        :access-error="accessError"
        :success="success"
        :operation-error="operationError"
        :saving="saving"
        :uncertain="uncertain"
        :pending="pending"
        @retry-access="retry++"
        @retry-attempt="execute()"
        @resume="execute"
      />
      <div
        v-if="showBulkBar"
        role="region"
        aria-label="Mehrfachauswahl-Aktionen"
        class="sticky top-18 z-30 flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-primary/35 bg-card/95 px-4 py-3 shadow-md backdrop-blur-sm"
      >
        <span class="text-sm font-semibold tabular-nums">
          {{ selectedIds.size }} {{ selectedIds.size === 1 ? 'Vorlage' : 'Vorlagen' }} ausgewählt
        </span>
        <div class="flex flex-wrap items-center gap-2">
          <Button
            variant="outline"
            size="sm"
            shape="pill"
            :disabled="saving || !listItems.length"
            @click="selectAllVisible"
          >
            Alle auswählen
          </Button>
          <Button
            variant="outline"
            size="sm"
            shape="pill"
            :disabled="saving || !selectedActiveTemplates.length"
            @click="executeBulkArchive(true)"
          >
            <Archive aria-hidden="true" />
            Archivieren ({{ selectedActiveTemplates.length }})
          </Button>
          <Button
            v-if="selectedArchivedTemplates.length"
            variant="outline"
            size="sm"
            shape="pill"
            :disabled="saving"
            @click="executeBulkArchive(false)"
          >
            <Archive aria-hidden="true" />
            Wiederherstellen ({{ selectedArchivedTemplates.length }})
          </Button>
          <Button
            v-if="selectedRemovableTargets.length || selectedIds.size === 0"
            variant="outline"
            size="sm"
            shape="pill"
            class="text-danger hover:border-danger/60 hover:bg-danger/10"
            :disabled="saving || !selectedRemovableTargets.length"
            @click="openBulkDelete"
          >
            <Trash2 aria-hidden="true" />
            Endgültig löschen ({{ selectedRemovableTargets.length }})
          </Button>
          <Button
            variant="ghost"
            size="sm"
            shape="pill"
            :disabled="saving || selectedIds.size === 0"
            @click="clearSelection"
          >
            Auswahl aufheben
          </Button>
        </div>
      </div>
      <section v-if="canBulkManage" class="min-w-0 space-y-4" aria-label="Geladene Kursvorlagen">
        <header class="flex flex-wrap items-center justify-between gap-2 px-1">
          <h3 class="font-display text-lg font-semibold tracking-tight">Geladene Vorlagen</h3>
          <span class="text-xs text-muted-foreground" aria-live="polite">
            {{ listItems.length }} von {{ rows.length }} geladenen Vorlagen
          </span>
        </header>
        <ul
          v-if="listItems.length"
          class="grid grid-cols-[repeat(auto-fill,minmax(min(100%,17rem),1fr))] gap-4"
        >
          <TemplateRow
            v-for="item in listItems"
            :key="item.row.id"
            :item="item.row"
            :selected="selected?.id === item.row.id"
            :removable="item.removable"
            :editable="canEditTemplate(item.row)"
            :selectable="true"
            :checked="selectedIds.has(item.row.id)"
            :busy="saving"
            :owner-name="
              item.row.owner_organisation_id ? owners.get(item.row.owner_organisation_id) : undefined
            "
            @toggle-select="toggleSelect"
            @select="bulkMode ? toggleSelect(item.row.id, false) : select(item.row)"
            @edit="openEdit(item.row)"
            @review="preview(item.row)"
          />
        </ul>
        <AsyncState v-if="loading" state="loading" />
        <AsyncState v-else-if="listFailure" :state="listFailure" @retry="load" />
        <AsyncState v-else-if="!listItems.length" state="empty" message="Keine passenden Vorlagen geladen." />
        <InfiniteSentinel v-if="more && !loading && !listFailure" @visible="load" />
      </section>
      <TemplateDirectoryList
        v-else
        :total="rows.length"
        :items="listItems"
        :selected-id="selected?.id"
        :loading="loading"
        :list-failure="listFailure"
        :more="more"
        :saving="saving"
        :owners="owners"
        @select="select"
        @review="preview"
        @load="load"
      />
    </section>
    <TemplateDirectoryInspector
      v-model:editor="editor"
      v-model:acknowledged="acknowledged"
      v-model:confirmation="confirmation"
      :selected="selected"
      :owners="owners"
      :roles="roles"
      :can-plan="canPlan"
      :show-actions="canShowActions"
      :reviewing="reviewing"
      :removable="selected ? removable(selected) : false"
      :saving="saving"
      :duplicating="duplicating"
      :checking="checking"
      :plan="plan"
      :linked="linked"
      :review-error="reviewError"
      @deselect="select()"
      @confirm="confirm"
      @cancel-review="cancelReview"
      @preview="preview"
      @duplicate="openDuplicate"
      @saved="saved"
    />

    <Dialog
      :open="!!duplicateTarget"
      title="Vorlage duplizieren"
      :description="duplicateTarget ? templateName(duplicateTarget) : undefined"
      @update:open="!$event && !duplicating && (duplicateTarget = undefined)"
    >
      <form class="grid gap-3 text-sm" @submit.prevent="submitDuplicate">
        <label class="grid gap-1.5 font-medium">
          Titel der neuen Vorlage
          <Input v-model="duplicateTitle" maxlength="200" required :disabled="duplicating" />
        </label>
        <Alert v-if="duplicateError" tone="destructive">{{ duplicateError }}</Alert>
        <div class="flex flex-wrap justify-end gap-2">
          <Button
            type="button"
            variant="outline"
            :disabled="duplicating"
            @click="duplicateTarget = undefined"
          >
            Abbrechen
          </Button>
          <Button type="submit" :disabled="duplicating || !duplicateTitle.trim()">
            {{ duplicating ? 'Wird dupliziert …' : 'Duplizieren' }}
          </Button>
        </div>
      </form>
    </Dialog>

    <Dialog
      :open="bulkDialogOpen"
      class="max-h-[90dvh] w-[min(46rem,calc(100%-2rem))]"
      title="Kursvorlagen endgültig löschen"
      description="Prüfung verknüpfter Durchführungen und schrittweise Löschung."
      @update:open="!$event && !saving && (bulkDialogOpen = false)"
    >
      <div class="grid gap-4 text-sm">
        <AsyncState v-if="bulkLoading" state="loading" />
        <template v-else>
          <Alert v-if="bulkNotice" tone="warning">{{ bulkNotice }}</Alert>
          <ul class="grid max-h-60 gap-2 overflow-y-auto">
            <li
              v-for="item in bulkItems"
              :key="item.row.id"
              class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-hairline bg-surface-muted/40 p-3"
            >
              <div class="min-w-0">
                <p class="font-medium wrap-anywhere">{{ templateName(item.row) }}</p>
                <p v-if="item.linkedCount > 0" class="text-xs text-muted-foreground">
                  {{ item.linkedCount }} verknüpfte Durchführung(en) verhindern die Löschung.
                </p>
              </div>
              <Badge
                :variant="
                  item.status === 'pending'
                    ? 'warning'
                    : item.status === 'deleted'
                      ? 'success'
                      : 'destructive'
                "
              >
                {{
                  item.status === 'pending'
                    ? 'Löschbar'
                    : item.status === 'deleted'
                      ? 'Gelöscht'
                      : item.status === 'blocked'
                        ? 'Blockiert'
                        : item.status === 'denied'
                          ? 'Kein Zugriff'
                          : 'Fehlgeschlagen'
                }}
              </Badge>
            </li>
          </ul>
          <div v-if="confirmableBulkItems.length" class="grid gap-3">
            <Alert tone="destructive">
              {{ confirmableBulkItems.length }}
              {{ confirmableBulkItems.length === 1 ? 'Vorlage wird' : 'Vorlagen werden' }}
              unwiderruflich gelöscht.
            </Alert>
            <Checkbox v-model="bulkAck" :disabled="saving">
              Ich verstehe, dass diese Löschung unwiderruflich ist.
            </Checkbox>
            <label class="grid gap-1 text-xs text-muted-foreground">
              Zur Bestätigung DELETE eingeben
              <Input
                v-model="bulkConfirmText"
                placeholder="DELETE"
                autocomplete="off"
                autocapitalize="off"
                :spellcheck="false"
                :disabled="saving"
              />
            </label>
          </div>
          <Alert v-else tone="info">Keine der ausgewählten Vorlagen ist derzeit löschbar.</Alert>
        </template>
      </div>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <Button variant="outline" :disabled="saving" @click="bulkDialogOpen = false">Schließen</Button>
          <Button
            v-if="confirmableBulkItems.length"
            variant="destructive"
            :disabled="!canConfirmBulk"
            @click="executeBulkDelete"
          >
            {{ confirmableBulkItems.length }} endgültig löschen
          </Button>
        </div>
      </template>
    </Dialog>
  </div>
</template>
