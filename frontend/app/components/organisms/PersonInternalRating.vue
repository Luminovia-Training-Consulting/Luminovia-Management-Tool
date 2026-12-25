<script setup lang="ts">
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import type { PersonRatingFeedback, PersonRatingState } from '~/composables/people/usePersonRating'

defineProps<{
  open: boolean
  loading: boolean
  saving: boolean
  error: 'denied' | 'unavailable' | undefined
  feedback: PersonRatingFeedback | undefined
  isSelf: boolean
  ratingData: PersonRatingState | undefined
  draftStars: number
  ratingChanged: boolean
}>()

const draftComment = defineModel<string>('draftComment', { required: true })

const emit = defineEmits<{
  'update:open': [value: boolean]
  'update:draftStars': [value: number]
  retry: []
  save: []
}>()
</script>
<template>
  <PortalDisclosure label="Interne Bewertung & Notiz" :open="open" @update:open="emit('update:open', $event)">
    <template #icon>
      <UIcon name="i-lucide-star" class="size-4 shrink-0 text-muted" aria-hidden="true" />
    </template>
    <div class="grid min-w-0 gap-4">
      <AsyncState v-if="loading" state="loading" />
      <AsyncState v-else-if="error" :state="error" @retry="emit('retry')" />
      <template v-else-if="isSelf">
        <p v-if="!ratingData?.received?.length" class="text-sm text-muted">
          Noch keine Bewertungen erhalten.
        </p>
        <ul v-else class="divide-y divide-hairline">
          <li
            v-for="item in ratingData.received"
            :key="item.id"
            class="grid gap-1.5 py-3 first:pt-0 last:pb-0"
          >
            <div class="flex flex-wrap items-center gap-2">
              <UBadge color="warning" variant="subtle" class="tabular-nums">{{ item.stars }} / 5</UBadge>
              <div class="flex items-center gap-0.5" :aria-label="`${item.stars} von 5 Sternen`">
                <UIcon
                  v-for="n in 5"
                  :key="n"
                  name="i-lucide-star"
                  class="size-3.5"
                  :class="n <= item.stars ? 'fill-current text-warning' : 'text-muted/40'"
                  aria-hidden="true"
                />
              </div>
            </div>
            <p v-if="item.comment" class="text-sm wrap-anywhere">{{ item.comment }}</p>
            <p v-else class="text-xs text-muted">Keine Notiz hinterlegt.</p>
          </li>
        </ul>
      </template>
      <p v-else-if="ratingData === null" class="text-sm text-muted">
        Du bist für eine interne Bewertung dieses Profils nicht freigegeben.
      </p>
      <form v-else-if="ratingData" class="grid min-w-0 gap-4" @submit.prevent="emit('save')">
        <div class="grid gap-2">
          <span class="block text-sm font-medium leading-none">Bewertung (1–5 Sterne)</span>
          <div class="flex flex-wrap items-center gap-1.5" role="group" aria-label="Sternebewertung">
            <UButton
              v-for="n in 5"
              :key="n"
              type="button"
              size="sm"
              square
              :color="draftStars === n ? 'primary' : 'neutral'"
              :variant="draftStars === n ? 'solid' : 'outline'"
              class="min-h-11 lg:min-h-9 size-11 lg:size-9 rounded-full"
              :aria-label="`${n} von 5 Sternen`"
              :aria-pressed="draftStars === n"
              :disabled="saving"
              @click="emit('update:draftStars', n)"
            >
              <UIcon
                name="i-lucide-star"
                class="size-4"
                :class="n <= draftStars ? 'fill-current' : ''"
                aria-hidden="true"
              />
            </UButton>
            <span v-if="draftStars" class="ms-2 text-sm text-muted tabular-nums"> {{ draftStars }} / 5 </span>
          </div>
        </div>
        <div class="grid gap-2">
          <div class="flex items-center justify-between gap-2">
            <label for="person-internal-rating-note" class="block text-sm font-medium leading-none">
              Interne Notiz
            </label>
            <span class="text-xs text-muted tabular-nums"> {{ draftComment.length }} / 2000 </span>
          </div>
          <UTextarea
            id="person-internal-rating-note"
            v-model="draftComment"
            :maxlength="2000"
            placeholder="Interne Beobachtungen oder Hinweise erfassen …"
            :disabled="saving"
            class="w-full"
          />
        </div>
        <UAlert
          v-if="feedback"
          :color="feedback.tone === 'destructive' ? 'error' : 'success'"
          variant="subtle"
          :role="feedback.tone === 'destructive' ? 'alert' : 'status'"
          :description="feedback.text"
        />
        <div class="flex flex-wrap gap-2">
          <UButton
            type="submit"
            color="primary"
            variant="solid"
            class="rounded-full"
            :disabled="
              saving ||
              draftStars < 1 ||
              draftStars > 5 ||
              draftComment.trim().length > 2000 ||
              !ratingChanged
            "
          >
            {{ saving ? 'Wird gespeichert …' : 'Bewertung speichern' }}
          </UButton>
        </div>
      </form>
    </div>
  </PortalDisclosure>
</template>
