import { computed, ref, shallowRef } from 'vue'
import { z } from 'zod'
import { sessionRequest } from '~/lib/order-request'
import type { PeopleContext } from '~/lib/people-details'

const receivedRatingSchema = z.object({
  id: z.string(),
  stars: z.number().int().min(1).max(5),
  comment: z.string(),
})

const personRatingSchema = z.union([
  z.null(),
  z.object({
    stars: z.number().int().min(1).max(5).nullable(),
    comment: z.string(),
    received: z.array(receivedRatingSchema).optional(),
  }),
])

const savedRatingSchema = z.object({
  stars: z.number().int().min(1).max(5),
  comment: z.string(),
})

export type PersonRatingState = z.infer<typeof personRatingSchema>
export type PersonRatingFeedback = { tone: 'success' | 'destructive'; text: string }

type UsePersonRatingOptions = {
  getContext: () => PeopleContext | undefined
  getUserId: () => string | undefined
  isSelf: () => boolean
}

export function usePersonRating(options: UsePersonRatingOptions) {
  const ratingOpen = ref(false)
  const ratingLoaded = ref(false)
  const ratingLoading = ref(false)
  const ratingSaving = ref(false)
  const ratingError = ref<'denied' | 'unavailable'>()
  const ratingFeedback = ref<PersonRatingFeedback>()
  const ratingData = shallowRef<PersonRatingState>()
  const ratingDraftStars = ref<number>(0)
  const ratingDraftComment = ref('')

  const ratingChanged = computed(() => {
    const current = ratingData.value
    if (!current || ratingDraftStars.value < 1 || ratingDraftStars.value > 5) return false
    return (
      current.stars !== ratingDraftStars.value || current.comment.trim() !== ratingDraftComment.value.trim()
    )
  })

  function resetRating() {
    ratingOpen.value = false
    ratingLoaded.value = false
    ratingLoading.value = false
    ratingSaving.value = false
    ratingError.value = undefined
    ratingFeedback.value = undefined
    ratingData.value = undefined
    ratingDraftStars.value = 0
    ratingDraftComment.value = ''
  }

  async function loadPersonRating() {
    const active = options.getContext()
    const targetId = options.getUserId()
    if (!active || !targetId || active.signal.aborted || ratingLoading.value) return
    ratingLoading.value = true
    ratingError.value = undefined
    ratingFeedback.value = undefined
    try {
      const raw = await sessionRequest(
        active.client,
        active.session,
        'person_rating',
        { p_person_id: targetId },
        active.signal,
      )
      if (active.signal.aborted || options.getUserId() !== targetId) return
      const parsed = personRatingSchema.parse(raw)
      ratingData.value = parsed
      ratingLoaded.value = true
      if (parsed && !options.isSelf()) {
        ratingDraftStars.value = parsed.stars ?? 0
        ratingDraftComment.value = parsed.comment
      }
    } catch (cause) {
      if (active.signal.aborted || options.getUserId() !== targetId) return
      const status =
        typeof cause === 'object' && cause !== null && 'status' in cause ? Number(cause.status) : undefined
      const code = typeof cause === 'object' && cause !== null && 'code' in cause ? String(cause.code) : ''
      ratingError.value = status === 401 || status === 403 || code === '42501' ? 'denied' : 'unavailable'
    } finally {
      if (!active.signal.aborted) ratingLoading.value = false
    }
  }

  function onRatingToggle(open: boolean) {
    ratingOpen.value = open
    if (open && !ratingLoaded.value && !ratingLoading.value) void loadPersonRating()
  }

  async function savePersonRating() {
    const active = options.getContext()
    const targetId = options.getUserId()
    if (!active || !targetId || options.isSelf() || active.signal.aborted || ratingSaving.value) return
    if (ratingDraftStars.value < 1 || ratingDraftStars.value > 5) {
      ratingFeedback.value = { tone: 'destructive', text: 'Bitte wähle 1 bis 5 Sterne.' }
      return
    }
    const comment = ratingDraftComment.value.trim()
    if (comment.length > 2000 || comment.includes('\0')) {
      ratingFeedback.value = {
        tone: 'destructive',
        text: 'Die Notiz darf höchstens 2.000 Zeichen ohne Nullzeichen enthalten.',
      }
      return
    }
    ratingSaving.value = true
    ratingFeedback.value = undefined
    try {
      const raw = await sessionRequest(
        active.client,
        active.session,
        'save_person_rating',
        { p_person_id: targetId, p_stars: ratingDraftStars.value, p_comment: comment || null },
        active.signal,
      )
      if (active.signal.aborted || options.getUserId() !== targetId) return
      const saved = savedRatingSchema.parse(raw)
      ratingData.value = saved
      ratingDraftStars.value = saved.stars
      ratingDraftComment.value = saved.comment
      ratingFeedback.value = { tone: 'success', text: 'Interne Bewertung gespeichert.' }
    } catch (cause) {
      if (active.signal.aborted || options.getUserId() !== targetId) return
      const status =
        typeof cause === 'object' && cause !== null && 'status' in cause ? Number(cause.status) : undefined
      const code = typeof cause === 'object' && cause !== null && 'code' in cause ? String(cause.code) : ''
      ratingFeedback.value = {
        tone: 'destructive',
        text:
          status === 401 || status === 403 || code === '42501'
            ? 'Keine Berechtigung zum Speichern dieser Bewertung.'
            : status === 400
              ? 'Bewertung ungültig. Bitte prüfe Sterne (1–5) und Notiz (max. 2.000 Zeichen).'
              : 'Bewertung konnte nicht gespeichert werden.',
      }
    } finally {
      if (!active.signal.aborted) ratingSaving.value = false
    }
  }

  return {
    ratingOpen,
    ratingLoading,
    ratingSaving,
    ratingError,
    ratingFeedback,
    ratingData,
    ratingDraftStars,
    ratingDraftComment,
    ratingChanged,
    resetRating,
    loadPersonRating,
    onRatingToggle,
    savePersonRating,
  }
}
