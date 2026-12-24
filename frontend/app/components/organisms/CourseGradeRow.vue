<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { markText, type GradeBook, type GradeChange } from '~/lib/course-gradebook'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
const props = defineProps<{
  row: GradeBook['learners'][number]
  policy: GradeBook['policy']
  editable: boolean
}>()
defineEmits<{ change: [action: GradeChange] }>()
const reason = ref('')
const mark = ref('')
const action = ref<'publish' | 'correct'>()
const bandItems = computed(() => [
  selectItem('Bitte wählen', ''),
  ...(props.policy?.bands ?? []).map((band) => selectItem(band.label, band.label)),
])
watch(
  () => [props.row.user_id, props.row.grade?.revision ?? 0, props.row.best_attempt?.id ?? ''] as const,
  () => {
    reason.value = ''
    mark.value = ''
    action.value = undefined
  },
)
const valid = computed(
  () =>
    (!props.row.grade || reason.value.trim().length >= 3) &&
    (action.value === 'publish' ||
      (props.policy?.scheme === 'percentage' ? /^(?:100|[0-9]{1,2})$/.test(mark.value) : !!mark.value)),
)
</script>
<template>
  <section class="list-row-virtual grid min-w-0 gap-2 border-t pt-3">
    <h4 class="font-semibold">{{ row.name }}</h4>
    <p>
      Veröffentlicht · {{ markText(row.grade) }}
      <span v-if="row.grade">· Version {{ row.grade.revision }}</span>
    </p>
    <p v-if="row.best_attempt">
      Bester Versuch · {{ row.best_attempt.score }} % ·
      {{ row.best_attempt.passed ? 'Bestanden' : 'Nicht bestanden' }}
    </p>
    <template v-if="editable && policy">
      <div v-if="!action" class="flex flex-wrap gap-2">
        <UButton
          v-if="row.preview && row.best_attempt"
          color="neutral"
          variant="outline"
          @click="action = 'publish'"
          >{{ markText(row.preview) }} veröffentlichen</UButton
        >
        <UButton v-if="row.grade" color="neutral" variant="outline" @click="action = 'correct'"
          >Note korrigieren</UButton
        >
      </div>
      <template v-else>
        <p v-if="action === 'publish'">
          Ergebnis {{ markText(row.preview) }} für {{ row.name }} veröffentlichen?
        </p>
        <label v-else class="grid gap-1"
          >Neue Note
          <UInput
            v-if="policy.scheme === 'percentage'"
            :model-value="mark"
            type="number"
            :min="0"
            :max="100"
            class="w-full"
            @update:model-value="mark = String($event ?? '')" />
          <USelect
            v-else
            :model-value="toSelectValue(mark)"
            :items="bandItems"
            class="w-full"
            @update:model-value="mark = fromSelectValue($event)"
        /></label>
        <label v-if="row.grade" class="grid gap-1"
          >Begründung (mindestens drei Zeichen)<UInput v-model="reason" :maxlength="500" class="w-full"
        /></label>
        <UButton
          color="primary"
          variant="solid"
          :disabled="!valid"
          @click="
            $emit(
              'change',
              action === 'publish'
                ? { kind: 'publish', user: row.user_id, reason }
                : { kind: 'correct', user: row.user_id, reason, value: mark },
            )
          "
          >Verbindlich veröffentlichen</UButton
        >
        <UButton color="neutral" variant="ghost" @click="action = undefined">Abbrechen</UButton>
      </template></template
    >
    <slot />
  </section>
</template>
