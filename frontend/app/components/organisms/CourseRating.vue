<script setup lang="ts">
import { Star } from 'lucide-vue-next'
import { computed, ref, watch } from 'vue'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Textarea from '~/components/ui/Textarea.vue'
import type { OwnReview, ReviewChange } from '~/lib/course-learning'
import { courseTime } from '~/lib/course-library'
import { featureAccent } from '~/lib/feature-accents'

const props = defineProps<{ course: OwnReview; disabled: boolean }>()
defineEmits<{ change: [action: ReviewChange] }>()
const previous = computed(() => (props.course.review?.deleted ? null : props.course.review))
const rating = ref(previous.value ? String(previous.value.rating) : '')
const hovered = ref(0)
const comment = ref(previous.value?.comment ?? '')
const withdrawing = ref(false)
const activeStars = computed(() => hovered.value || Number(rating.value) || 0)

function stepRating(delta: number) {
  if (props.disabled) return
  const current = Number(rating.value) || 0
  const next = Math.min(5, Math.max(1, current ? current + delta : delta > 0 ? 1 : 5))
  rating.value = String(next)
}

watch(
  () => [props.course.review?.id, props.course.review?.version, props.course.review?.deleted] as const,
  () => {
    const next = previous.value
    rating.value = next ? String(next.rating) : ''
    hovered.value = 0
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
      @submit.prevent="rating && $emit('change', { kind: 'save', rating: Number(rating), comment })"
    >
      <FieldLabel label="Bewertung">
        <div class="flex flex-wrap items-center gap-3">
          <div
            class="inline-flex items-center gap-1"
            role="radiogroup"
            aria-label="Sternebewertung"
            @mouseleave="hovered = 0"
            @keydown.arrow-right.prevent="stepRating(1)"
            @keydown.arrow-up.prevent="stepRating(1)"
            @keydown.arrow-left.prevent="stepRating(-1)"
            @keydown.arrow-down.prevent="stepRating(-1)"
          >
            <Button
              v-for="n in 5"
              :key="n"
              type="button"
              variant="ghost"
              size="icon-sm"
              shape="pill"
              role="radio"
              :disabled="disabled"
              :aria-checked="Number(rating) === n"
              :aria-label="`${n} von 5 Sternen`"
              class="transition-transform hover:scale-110"
              @mouseenter="hovered = n"
              @focus="hovered = n"
              @blur="hovered = 0"
              @click="rating = String(n)"
            >
              <Star
                class="size-5 transition-colors"
                :class="n <= activeStars ? 'fill-warning text-warning' : 'text-muted-foreground/50'"
                aria-hidden="true"
              />
            </Button>
          </div>
          <span class="text-xs font-medium text-muted-foreground tabular-nums">
            {{ rating ? `${rating} / 5 Sterne` : 'Bitte wählen' }}
          </span>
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
