<script setup lang="ts">
import { computed, defineAsyncComponent, ref } from 'vue'
import { useRuntimeConfig } from '#app'
import type { CompanyContext, Company, CompanyContact } from '~/lib/company-directory'
import {
  companyColumns,
  contactColumns,
  directoryPreview,
  exportCompany,
  exportContacts,
  importDirectory,
  directoryTransferAccess,
  pageSize,
} from '~/lib/company-transfer'
import { downloadCsv, downloadJson } from '~/lib/csv-export'
const TableTransfer = defineAsyncComponent(() => import('./TableTransfer.vue'))
const TakeoverExemption = defineAsyncComponent(() => import('./TakeoverExemption.vue'))
const props = withDefaults(
  defineProps<{
    ctx: CompanyContext
    company?: Company
    contacts?: CompanyContact[]
    hideTrigger?: boolean
  }>(),
  { hideTrigger: false },
)
defineEmits<{ changed: [] }>()
const config = useRuntimeConfig().public
const visible = ref(false),
  admin = ref(false),
  failed = ref(false),
  busy = ref(false)
const canImport = computed(() => config.installationEdition === 'internal')
const activeContacts = computed(
  () => props.contacts?.filter((row) => !row.archived_at && row.organisation_id === props.company?.id) ?? [],
)
const active = computed(() => activeContacts.value.map((row) => row.id))
function exportContactsCsv() {
  if (!activeContacts.value.length || !props.company) return
  downloadCsv(
    `luminovia-kontakte-${props.company.id.slice(0, 8)}.csv`,
    ['Name', 'Position', 'E-Mail', 'Telefon', 'ID'],
    activeContacts.value.map((row) => [
      row.name ?? '',
      row.position ?? '',
      row.email ?? '',
      row.phone ?? '',
      row.id,
    ]),
  )
}
function exportAllContactsJson() {
  if (!activeContacts.value.length || !props.company) return
  downloadJson(
    {
      company_id: props.company.id,
      company_name: props.company.name,
      exported_at: new Date().toISOString(),
      count: activeContacts.value.length,
      contacts: activeContacts.value,
    },
    `luminovia-kontakte-${props.company.id.slice(0, 8)}.json`,
  )
}
async function open() {
  if (busy.value || !canImport.value) return
  busy.value = true
  failed.value = false
  try {
    admin.value = (await directoryTransferAccess(props.ctx)).admin
    visible.value = true
  } catch {
    failed.value = true
  } finally {
    busy.value = false
  }
}
defineExpose({ open, busy, canImport })
</script>
<template>
  <div v-if="canImport && (!hideTrigger || visible || failed)" class="grid min-w-0 gap-2 text-sm">
    <UButton
      v-if="!hideTrigger"
      color="neutral"
      variant="outline"
      class="h-auto whitespace-normal"
      :disabled="busy"
      @click="open"
      >{{ company ? 'Datenaustausch und Einstellungen' : 'Unternehmen importieren' }}</UButton
    >
    <UAlert
      v-if="failed"
      color="error"
      variant="subtle"
      role="alert"
      description="Berechtigung für den Datenaustausch konnte nicht bestätigt werden."
    />
    <UModal
      v-if="visible"
      :open="visible"
      :title="company ? 'Kontakte importieren & Daten exportieren' : 'Unternehmen importieren'"
      :description="company?.name ?? 'Tabellendaten prüfen und übernehmen.'"
      :ui="{
        content: 'max-h-[92dvh] w-[min(48rem,calc(100%-2rem))] max-w-none',
        body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain p-5',
      }"
      @update:open="!$event && (visible = false)"
    >
      <template #body>
        <div class="grid min-w-0 gap-4">
          <TakeoverExemption v-if="admin && company" :ctx="ctx" kind="organisation" :id="company.id" />
          <TableTransfer
            v-slot="{ run, busy: working }"
            in-dialog
            :label="company ? 'Kontakte importieren und Daten exportieren' : 'Unternehmen importieren'"
            :ctx="ctx"
            :name="company ? 'contacts' : 'companies'"
            :headers="company ? contactColumns : companyColumns"
            :read="(file) => directoryPreview(file, company)"
            :save="(row) => importDirectory(ctx, company, row)"
            @changed="$emit('changed')"
          >
            <template v-if="company">
              <p class="text-sm text-muted-foreground">
                Der Export enthält interne Notizen (bei geteilten JSON-Paketen). Für Kontakte werden nur
                geladene, aktive Personen dieses Unternehmens einbezogen.
              </p>
              <div class="flex flex-wrap gap-2">
                <UButton
                  color="neutral"
                  variant="outline"
                  class="rounded-full"
                  :disabled="working"
                  @click="run(() => exportCompany(ctx, company!))"
                  >Unternehmen als JSON</UButton
                >
                <UButton
                  v-if="activeContacts.length"
                  color="neutral"
                  variant="outline"
                  class="rounded-full"
                  :disabled="working"
                  @click="exportContactsCsv"
                  >Kontakte als CSV</UButton
                >
                <UButton
                  v-if="activeContacts.length"
                  color="neutral"
                  variant="outline"
                  class="rounded-full"
                  :disabled="working"
                  @click="exportAllContactsJson"
                  >Alle Kontakte als JSON</UButton
                >
                <UButton
                  v-for="part in Math.ceil(active.length / pageSize)"
                  :key="part"
                  color="neutral"
                  variant="outline"
                  class="rounded-full"
                  :disabled="working"
                  @click="
                    run(() =>
                      exportContacts(
                        ctx,
                        company!,
                        active.slice((part - 1) * pageSize, part * pageSize),
                        part,
                      ),
                    )
                  "
                  >Kontakte {{ (part - 1) * pageSize + 1 }}–{{ Math.min(active.length, part * pageSize) }} als
                  JSON</UButton
                >
              </div>
            </template>
          </TableTransfer>
        </div>
      </template>
    </UModal>
  </div>
</template>
