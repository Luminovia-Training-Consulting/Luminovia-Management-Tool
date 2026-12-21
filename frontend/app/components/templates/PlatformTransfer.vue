<script setup lang="ts">
import { ArrowLeft } from 'lucide-vue-next'
import PageTitle from '~/components/atoms/PageTitle.vue'
import JsonEditor from '~/components/molecules/JsonEditor.vue'
import PlatformConfirmControls from '~/components/molecules/PlatformConfirmControls.vue'
import TransferDiagnostic from '~/components/molecules/TransferDiagnostic.vue'
import PlatformPlanBuilder from '~/components/organisms/PlatformPlanBuilder.vue'
import PlatformReceipt from '~/components/organisms/PlatformReceipt.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { usePlatformTransfer } from '~/composables/platform/usePlatformTransfer'
import type { AdminContext } from '~/lib/admin'
import { platformDocumentSchema } from '../../../shared/platform/contracts'
import { linkedPlanExample, publishAssignmentExample } from '../../../shared/platform/resources'

const props = defineProps<{ ctx: AdminContext }>()
const {
  resources,
  kind,
  selection,
  action,
  showTarget,
  keyword,
  target,
  hits,
  more,
  searched,
  source,
  issue,
  review,
  receipt,
  deletion,
  confirmation,
  busy,
  writable,
  deleting,
  confirmable,
  revision,
  changeSource,
  load,
  scaffold,
  run,
  search,
  preview,
  resume,
  apply,
  selectFile,
  save,
  saveSource,
} = usePlatformTransfer(props.ctx)
</script>

<template>
  <div class="mx-auto grid min-w-0 max-w-6xl gap-5">
    <header class="flex flex-wrap items-center justify-between gap-3">
      <div>
        <PageTitle title="JSON-Import und Export" :level="2" />
        <p class="mt-1 text-sm text-muted-foreground">
          Daten abrufen, Änderungen prüfen und erst nach Bestätigung speichern.
        </p>
      </div>
      <Button variant="outline" as-child>
        <NuxtLink to="/admin/platform"><ArrowLeft aria-hidden="true" />Plattform</NuxtLink>
      </Button>
    </header>
    <div class="grid min-w-0 items-start gap-4 lg:grid-cols-[19rem_minmax(0,1fr)]">
      <PlatformPlanBuilder
        v-model:kind="kind"
        v-model:action="action"
        v-model:target="target"
        v-model:keyword="keyword"
        :resources="resources"
        :selection="selection"
        :show-target="showTarget"
        :hits="hits"
        :more="!!more"
        :searched="searched"
        :revision="revision"
        :busy="!!busy"
        :busy-search="busy === 'search'"
        @search="search()"
        @next="search(true)"
        @scaffold="scaffold"
        @save-schema="save(platformDocumentSchema(resources), 'schema')"
        @save-linked="save(linkedPlanExample, 'beispiel')"
        @save-assignment="save(publishAssignmentExample, 'auftrag')"
      />
      <div class="grid min-w-0 gap-4">
        <Card class="min-w-0 p-4 sm:p-5">
          <JsonEditor
            :model-value="source"
            label="Plattformplan"
            hint="JSON bis 512 KiB · maximal 25 Schritte. Beim Bearbeiten verfällt die bisherige Vorschau."
            :disabled="!!busy"
            :busy="busy === 'preview'"
            @update:model-value="changeSource"
            @select="selectFile"
            @check="preview"
            @save="saveSource"
          />
        </Card>
        <TransferDiagnostic v-if="issue" :issue="issue" :request="review?.id" />
        <PlatformReceipt
          v-if="review"
          :result="receipt ?? review.result"
          :request="review.id"
          :disabled="!!busy"
          @save="save"
          @edit="load"
        >
          <PlatformConfirmControls
            v-model:confirmation="confirmation"
            :writable="writable"
            :deleting="deleting"
            :can-confirm="review.result.results[0]?.values?.can_confirm === true"
            :confirmable="confirmable"
            :busy="!!busy"
            :applying="busy === 'apply'"
            :deletion="deletion"
            @apply="apply"
            @resume="run('apply', resume)"
          />
        </PlatformReceipt>
      </div>
    </div>
  </div>
</template>
