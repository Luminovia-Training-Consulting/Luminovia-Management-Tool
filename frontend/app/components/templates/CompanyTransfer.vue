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
import Button from '~/components/ui/Button.vue'
const TableTransfer = defineAsyncComponent(() => import('./TableTransfer.vue'))
const TakeoverExemption = defineAsyncComponent(() => import('./TakeoverExemption.vue'))
const props = defineProps<{ ctx: CompanyContext; company?: Company; contacts?: CompanyContact[] }>()
defineEmits<{ changed: [] }>()
const config = useRuntimeConfig().public
const visible = ref(false),
  admin = ref(false),
  failed = ref(false),
  busy = ref(false)
const active = computed(
  () =>
    props.contacts
      ?.filter((row) => !row.archived_at && row.organisation_id === props.company?.id)
      .map((row) => row.id) ?? [],
)
async function open() {
  if (busy.value) return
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
</script>
<template>
  <div v-if="config.installationEdition === 'internal'" class="grid min-w-0 gap-2 text-sm">
    <Button
      v-if="!visible"
      variant="outline"
      class="h-auto whitespace-normal"
      :disabled="busy"
      @click="open"
      >{{ company ? 'Datenaustausch und Einstellungen' : 'Unternehmen importieren' }}</Button
    >
    <p v-if="failed" role="alert">Berechtigung für den Datenaustausch konnte nicht bestätigt werden.</p>
    <template v-if="visible">
      <TakeoverExemption v-if="admin && company" :ctx="ctx" kind="organisation" :id="company.id" />
      <TableTransfer
        v-slot="{ run, busy: working }"
        :label="company ? 'Kontakte importieren und Daten exportieren' : 'Unternehmen importieren'"
        :ctx="ctx"
        :name="company ? 'contacts' : 'companies'"
        :headers="company ? contactColumns : companyColumns"
        :read="(file) => directoryPreview(file, company)"
        :save="(row) => importDirectory(ctx, company, row)"
        @changed="$emit('changed')"
      >
        <template v-if="company">
          <p>
            Der Export enthält interne Notizen. Für Kontakte werden nur geladene, aktive Personen dieses
            Unternehmens einbezogen.
          </p>
          <div class="flex flex-wrap gap-2">
            <Button variant="outline" :disabled="working" @click="run(() => exportCompany(ctx, company!))"
              >Unternehmen als JSON</Button
            >
            <Button
              v-for="part in Math.ceil(active.length / pageSize)"
              :key="part"
              variant="outline"
              :disabled="working"
              @click="
                run(() =>
                  exportContacts(ctx, company!, active.slice((part - 1) * pageSize, part * pageSize), part),
                )
              "
              >Kontakte {{ (part - 1) * pageSize + 1 }}–{{ Math.min(active.length, part * pageSize) }} als
              JSON</Button
            >
          </div>
        </template>
      </TableTransfer>
    </template>
  </div>
</template>
