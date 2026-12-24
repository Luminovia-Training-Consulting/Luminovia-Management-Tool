<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import type { OwnReview, ReviewChange } from '~/lib/course-learning'
import { courseTime } from '~/lib/course-library'
import { featureAccent } from '~/lib/feature-accents'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import Alert from '~/components/ui/Alert.vue'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
const props = defineProps<{ course: OwnReview; disabled: boolean }>()
defineEmits<{ change: [action: ReviewChange] }>()
const previous = computed(() => (props.course.review?.deleted ? null : props.course.review))
const rating = ref(previous.value ? String(previous.value.rating) : '')
const comment = ref(previous.value?.comment ?? '')
const withdrawing = ref(false)
watch(
  () => [props.course.review?.id, props.course.review?.version, props.course.review?.deleted] as const,
  () => {
    const next = previous.value
    rating.value = next ? String(next.rating) : ''
    comment.value = next?.comment ?? ''
    withdrawing.value = false
  },
)
</script>
<template>
  <Card
    :accent="featureAccent(course.course_run_id).tone"
    class="grid min-w-0 content-start gap-4 rounded-2xl text-sm"
  >
    <header class="space-y-1">
      <h3 class="font-display text-lg font-semibold tracking-tight wrap-anywhere">{{ course.title }}</h3>
      <p class="text-muted-foreground tabular-nums">
        {{ course.lecturer_name }} · {{ courseTime(course.ends_at, null) }}
      </p>
    </header>
    <Alert v-if="previous?.hidden" tone="warning">
      Bewertung ausgeblendet. {{ previous.moderation_reason }}
    </Alert>
    <Alert v-if="withdrawing" tone="destructive" class="grid gap-3">
      <p>Diese Bewertung dauerhaft zurückziehen?</p>
      <div class="flex flex-wrap gap-2">
        <Button
          size="sm"
          shape="pill"
          :disabled="disabled"
          variant="destructive"
          @click="$emit('change', { kind: 'withdraw' })"
          >Bewertung zurückziehen</Button
        >
        <Button size="sm" shape="pill" variant="outline" :disabled="disabled" @click="withdrawing = false"
          >Abbrechen</Button
        >
      </div>
    </Alert>
    <form
      v-else
      class="grid min-w-0 gap-3.5"
      @submit.prevent="$emit('change', { kind: 'save', rating: Number(rating), comment })"
    >
      <FieldLabel label="Bewertung">
        <div class="grid gap-2">
          <div class="flex flex-wrap gap-1.5" role="group" aria-label="Schnellauswahl Bewertung">
            <Button
              v-for="n in 5"
              :key="n"
              type="button"
              size="sm"
              shape="pill"
              :disabled="disabled"
              :variant="rating === String(n) ? 'default' : 'outline'"
              :aria-pressed="rating === String(n)"
              :aria-label="`${n} von 5 Sternen`"
              @click="rating = String(n)"
            >
              {{ n }}
            </Button>
          </div>
          <Select v-model="rating" :disabled="disabled" required>
            <option value="">Bitte wählen</option>
            <option v-for="n in 5" :key="n" :value="String(n)">{{ n }} von 5</option>
          </Select>
        </div>
      </FieldLabel>
      <FieldLabel label="Kommentar">
        <div class="grid gap-1">
          <Textarea v-model="comment" :disabled="disabled" maxlength="2000" rows="3" />
          <p class="text-right text-xs text-muted-foreground tabular-nums">{{ comment.length }} / 2000</p>
        </div>
      </FieldLabel>
      <div class="flex flex-wrap gap-2 pt-1">
        <Button type="submit" shape="pill" :disabled="disabled || !rating">Bewertung speichern</Button>
        <Button
          v-if="previous"
          variant="outline"
          shape="pill"
          :disabled="disabled"
          @click="withdrawing = true"
          >Zurückziehen</Button
        >
      </div>
    </form>
  </Card>
</template>
