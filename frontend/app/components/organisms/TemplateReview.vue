<script setup lang="ts">
import { computed } from 'vue'
import { humanizeDeletionDependency } from '~/lib/entity-removal'
import type { TemplatePlan, RunPlan } from '~/lib/template-removal'

const props = defineProps<{
  plan?: TemplatePlan | RunPlan
  run?: boolean
  linked: { id: string }[]
  busy: boolean
  failure?: string
  canSkip?: boolean
}>()
const acknowledged = defineModel<boolean>('acknowledged', { required: true })
const confirmation = defineModel<string>('confirmation', { required: true })
const emit = defineEmits<{ confirm: []; cancel: []; retry: []; skip: [] }>()

const countEntries = computed(() => Object.entries(props.plan?.counts ?? {}))
const canConfirm = computed(() => acknowledged.value && confirmation.value.trim() === 'DELETE')

function submitConfirm() {
  const trimmed = confirmation.value.trim()
  if (!acknowledged.value || trimmed !== 'DELETE') return
  confirmation.value = trimmed
  emit('confirm')
}
</script>

<template>
  <section class="space-y-4 border-t border-hairline pt-4 text-sm" aria-label="Löschvorschau">
    <h3 class="flex items-center gap-2 font-semibold text-danger">
      <UIcon name="i-lucide-alert-triangle" class="size-4" aria-hidden="true" />{{
        run ? 'Durchführung' : 'Vorlage'
      }}
      endgültig löschen
    </h3>
    <p v-if="busy" role="status">Anfrage wird verarbeitet …</p>
    <p v-else-if="failure" role="alert">{{ failure }}</p>
    <div v-else-if="linked.length" class="space-y-2">
      <p role="alert">Diese Vorlage wird noch verwendet. Verknüpfte Kurse verhindern die Löschung.</p>
      <UButton
        v-for="(linkedRun, index) in linked"
        :key="linkedRun.id"
        :to="{ path: '/courses', query: { run: linkedRun.id } }"
        color="primary"
        variant="link"
        class="w-full justify-start px-0"
      >
        Durchführung {{ index + 1 }} öffnen
      </UButton>
    </div>
    <template v-else-if="plan">
      <p class="font-medium wrap-anywhere">{{ plan.label }}</p>
      <div v-if="!plan.can_confirm || plan.blockers.length" role="alert">
        <p>Geschützte Verknüpfungen verhindern die Löschung.</p>
        <ul class="mt-2 list-inside list-disc">
          <li v-for="(blocker, index) in plan.blockers" :key="index" :title="blocker.kind">
            {{ humanizeDeletionDependency(blocker.kind) }} ({{ blocker.count }})
          </li>
        </ul>
      </div>
      <template v-else>
        <p>
          Die {{ run ? 'Durchführung' : 'Vorlage' }} und die folgenden Zuordnungen werden unwiderruflich
          gelöscht. Es gibt keinen Papierkorb.
        </p>
        <ul v-if="countEntries.length" class="list-inside list-disc wrap-anywhere">
          <li v-for="[name, count] in countEntries" :key="name" :title="name">
            {{ humanizeDeletionDependency(name) }} ({{ count }})
          </li>
        </ul>
        <UButton
          color="neutral"
          variant="outline"
          type="button"
          class="w-full whitespace-normal aria-pressed:bg-secondary"
          :aria-pressed="acknowledged"
          @click="acknowledged = !acknowledged"
          >{{ acknowledged ? 'Löschumfang bestätigt' : 'Löschumfang bestätigen' }}</UButton
        >
        <label class="grid gap-2">
          Zur Bestätigung DELETE eingeben
          <UInput
            :model-value="confirmation"
            autocomplete="off"
            autocapitalize="off"
            :spellcheck="false"
            class="w-full"
            @update:model-value="confirmation = String($event ?? '')"
          />
        </label>
        <UButton
          type="button"
          color="error"
          variant="solid"
          class="w-full whitespace-normal"
          :disabled="!canConfirm"
          @click="submitConfirm"
          >Jetzt endgültig löschen</UButton
        >
      </template>
    </template>
    <div v-if="!busy" class="flex flex-wrap gap-2">
      <UButton color="neutral" variant="outline" @click="emit('cancel')">Abbrechen</UButton>
      <UButton
        v-if="canSkip && (failure || linked.length || plan?.blockers.length || !plan?.can_confirm)"
        color="neutral"
        variant="outline"
        @click="emit('skip')"
      >
        Überspringen
      </UButton>
      <UButton
        v-if="failure || linked.length || plan?.blockers.length || !plan?.can_confirm"
        color="neutral"
        variant="ghost"
        @click="emit('retry')"
      >
        Neu prüfen
      </UButton>
    </div>
  </section>
</template>
