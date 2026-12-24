<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { markText, type GradeBook, type GradeChange } from '~/lib/course-gradebook'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import Button from '~/components/ui/Button.vue'
const props = defineProps<{
  row: GradeBook['learners'][number]
  policy: GradeBook['policy']
  editable: boolean
}>()
defineEmits<{ change: [action: GradeChange] }>()
const reason = ref('')
const mark = ref('')
const action = ref<'publish' | 'correct'>()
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
        <Button v-if="row.preview && row.best_attempt" variant="outline" @click="action = 'publish'"
          >{{ markText(row.preview) }} veröffentlichen</Button
        >
        <Button v-if="row.grade" variant="outline" @click="action = 'correct'">Note korrigieren</Button>
      </div>
      <template v-else>
        <p v-if="action === 'publish'">
          Ergebnis {{ markText(row.preview) }} für {{ row.name }} veröffentlichen?
        </p>
        <label v-else
          >Neue Note
          <Input v-if="policy.scheme === 'percentage'" v-model="mark" type="number" min="0" max="100" />
          <Select v-else v-model="mark"
            ><option value="">Bitte wählen</option>
            <option v-for="band in policy.bands" :key="band.label" :value="band.label">
              {{ band.label }}
            </option></Select
          ></label
        >
        <label v-if="row.grade"
          >Begründung (mindestens drei Zeichen)<Input v-model="reason" maxlength="500"
        /></label>
        <Button
          :disabled="!valid"
          @click="
            $emit(
              'change',
              action === 'publish'
                ? { kind: 'publish', user: row.user_id, reason }
                : { kind: 'correct', user: row.user_id, reason, value: mark },
            )
          "
          >Verbindlich veröffentlichen</Button
        >
        <Button variant="ghost" @click="action = undefined">Abbrechen</Button>
      </template></template
    >
    <slot />
  </section>
</template>
