<script setup lang="ts">
import { ref } from 'vue'
import type { OwnReview, ReviewChange } from '~/lib/course-learning'
import { courseTime } from '~/lib/course-library'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
const props = defineProps<{ course: OwnReview; disabled: boolean }>()
defineEmits<{ change: [action: ReviewChange] }>()
const previous = props.course.review?.deleted ? null : props.course.review
const rating = ref(previous ? String(previous.rating) : '')
const comment = ref(previous?.comment ?? '')
const withdrawing = ref(false)
</script>
<template>
  <Card class="grid min-w-0 content-start gap-3 text-sm">
    <header>
      <h2 class="wrap-anywhere text-base font-semibold">{{ course.title }}</h2>
      <p class="text-muted-foreground">{{ course.lecturer_name }} · {{ courseTime(course.ends_at, null) }}</p>
    </header>
    <p v-if="previous?.hidden">Bewertung ausgeblendet. {{ previous.moderation_reason }}</p>
    <div v-if="withdrawing" class="grid gap-3">
      <p>Diese Bewertung dauerhaft zurückziehen?</p>
      <Button :disabled="disabled" variant="destructive" @click="$emit('change', { kind: 'withdraw' })"
        >Bewertung zurückziehen</Button
      ><Button variant="outline" :disabled="disabled" @click="withdrawing = false">Abbrechen</Button>
    </div>
    <form
      v-else
      class="grid min-w-0 gap-3"
      @submit.prevent="$emit('change', { kind: 'save', rating: Number(rating), comment })"
    >
      <label
        >Bewertung<Select v-model="rating" :disabled="disabled" required
          ><option value="">Bitte wählen</option>
          <option v-for="n in 5" :key="n" :value="String(n)">{{ n }} von 5</option></Select
        ></label
      >
      <label>Kommentar<Textarea v-model="comment" :disabled="disabled" maxlength="2000" rows="3" /></label>
      <div class="flex flex-wrap gap-2">
        <Button type="submit" :disabled="disabled || !rating">Bewertung speichern</Button
        ><Button v-if="previous" variant="outline" :disabled="disabled" @click="withdrawing = true"
          >Zurückziehen</Button
        >
      </div>
    </form>
  </Card>
</template>
