<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import type { OwnReview, ReviewChange } from '~/lib/course-learning'
import { courseTime } from '~/lib/course-library'
import { featureAccent } from '~/lib/feature-accents'
import { portalCardClass } from '~/lib/tones'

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
  <UCard
    :class="portalCardClass({ accent: featureAccent(course.course_run_id).tone })"
    :ui="{ body: 'grid min-w-0 content-start gap-4 text-sm' }"
  >
    <header class="space-y-1">
      <h3 class="font-display text-lg font-semibold tracking-tight wrap-anywhere">{{ course.title }}</h3>
      <p class="text-muted-foreground tabular-nums">
        {{ course.lecturer_name }} · {{ courseTime(course.ends_at, null) }}
      </p>
    </header>
    <UAlert
      v-if="previous?.hidden"
      color="warning"
      variant="soft"
      role="status"
      :description="
        previous.moderation_reason
          ? `Bewertung ausgeblendet. ${previous.moderation_reason}`
          : 'Bewertung ausgeblendet.'
      "
    />
    <UAlert
      v-if="withdrawing"
      color="error"
      variant="soft"
      role="alert"
      description="Diese Bewertung dauerhaft zurückziehen?"
    >
      <template #actions>
        <div class="flex flex-wrap gap-2">
          <UButton
            size="sm"
            color="error"
            variant="solid"
            class="rounded-full"
            :disabled="disabled"
            @click="$emit('change', { kind: 'withdraw' })"
          >
            Bewertung zurückziehen
          </UButton>
          <UButton
            size="sm"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="disabled"
            @click="withdrawing = false"
          >
            Abbrechen
          </UButton>
        </div>
      </template>
    </UAlert>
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
            <UButton
              v-for="n in 5"
              :key="n"
              type="button"
              color="neutral"
              variant="ghost"
              size="sm"
              square
              role="radio"
              :disabled="disabled"
              :aria-checked="Number(rating) === n"
              :aria-label="`${n} von 5 Sternen`"
              class="rounded-full transition-transform hover:scale-110"
              @mouseenter="hovered = n"
              @focus="hovered = n"
              @blur="hovered = 0"
              @click="rating = String(n)"
            >
              <UIcon
                name="i-lucide-star"
                class="size-5 transition-colors"
                :class="n <= activeStars ? 'text-warning' : 'text-muted-foreground/50'"
                aria-hidden="true"
              />
            </UButton>
          </div>
          <span class="text-xs font-medium text-muted-foreground tabular-nums">
            {{ rating ? `${rating} / 5 Sterne` : 'Bitte wählen' }}
          </span>
        </div>
      </FieldLabel>
      <FieldLabel label="Kommentar">
        <div class="grid gap-1">
          <UTextarea v-model="comment" :disabled="disabled" maxlength="2000" :rows="3" class="w-full" />
          <p class="text-right text-xs text-muted-foreground tabular-nums">{{ comment.length }} / 2000</p>
        </div>
      </FieldLabel>
      <div class="flex flex-wrap gap-2 pt-1">
        <UButton type="submit" class="rounded-full" :disabled="disabled || !rating">
          Bewertung speichern
        </UButton>
        <UButton
          v-if="previous"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="disabled"
          @click="withdrawing = true"
        >
          Zurückziehen
        </UButton>
      </div>
    </form>
  </UCard>
</template>
