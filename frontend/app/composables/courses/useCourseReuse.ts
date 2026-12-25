import { computed, onScopeDispose, ref, shallowRef, watch, type ComputedRef } from 'vue'
import { courseTitle, type CourseDetail } from '~/lib/course-library'
import {
  canRequestCourseCopyPreview,
  classifyCourseReuseError,
  commitCourseCopy,
  courseReuseErrorMessages,
  defaultCopyOptions,
  loadCourseReuseOffers,
  normalizeCopyOptions,
  previewCourseCopy,
  scheduleModeLabels,
  templateModeLabels,
  todayInTimeZone,
  type CopyOfferOption,
  type CopyOptions,
  type CopyPlan,
  type CourseReuseErrorKind,
  type ScheduleMode,
  type TemplateMode,
} from '~/lib/course-reuse'
import { retries } from '~/lib/request-key'
import type { RequestContext } from '~/lib/scoped-rpc'
import { EMPTY_SELECT_VALUE, fromSelectValue, selectItem, type PortalSelectItem } from '~/lib/select-items'

export interface UseCourseReuseOptions {
  course: ComputedRef<CourseDetail | undefined>
  open: ComputedRef<boolean>
  createContext: (signal: AbortSignal) => RequestContext | undefined
  onCreated: (courseRunId: string) => void
}

export function useCourseReuse(opts: UseCourseReuseOptions) {
  const online = ref(typeof navigator === 'undefined' ? true : navigator.onLine !== false)
  const options = ref<CopyOptions>({
    template: 'reuse',
    title: '',
    schedule: 'none',
    first_day: '',
    delivery: true,
    venue: false,
    contact: false,
    preparation: false,
    materials: false,
    offer_id: null,
    offer_requirements: false,
  })
  const offers = shallowRef<CopyOfferOption[]>([])
  const offersLoading = ref(false)
  const offersError = ref(false)
  const review = shallowRef<{ signature: string; preview: CopyPlan } | null>(null)
  const pending = ref(false)
  const committing = ref(false)
  const errorKind = ref<CourseReuseErrorKind | null>(null)

  const requestKey = retries()
  let offersController: AbortController | undefined
  let commandController: AbortController | undefined

  const onOnline = () => {
    online.value = true
  }
  const onOffline = () => {
    online.value = false
  }
  if (typeof window !== 'undefined') {
    window.addEventListener('online', onOnline)
    window.addEventListener('offline', onOffline)
  }

  onScopeDispose(() => {
    offersController?.abort()
    commandController?.abort()
    if (typeof window !== 'undefined') {
      window.removeEventListener('online', onOnline)
      window.removeEventListener('offline', onOffline)
    }
  })

  const hasOrganisation = computed(() => Boolean(opts.course.value?.organisation_id))
  const hasSessions = computed(() => (opts.course.value?.course_sessions.length ?? 0) > 0)
  const minFirstDay = computed(() => todayInTimeZone(opts.course.value?.time_zone))

  const normalizedOptions = computed(() =>
    normalizeCopyOptions(options.value, hasOrganisation.value, hasSessions.value),
  )
  const signature = computed(() => JSON.stringify(normalizedOptions.value))
  const preview = computed(() =>
    review.value && review.value.signature === signature.value ? review.value.preview : null,
  )
  const canPreview = computed(() =>
    Boolean(
      opts.course.value &&
      online.value &&
      !pending.value &&
      canRequestCourseCopyPreview(normalizedOptions.value, minFirstDay.value),
    ),
  )
  const errorMessage = computed(() => (errorKind.value ? courseReuseErrorMessages[errorKind.value] : ''))

  const templateModeItems = computed<PortalSelectItem[]>(() =>
    (['reuse', 'copy', 'blank'] as const).map((mode) => ({
      label: templateModeLabels[mode],
      value: mode,
    })),
  )

  const scheduleModeItems = computed<PortalSelectItem[]>(() => {
    const items: PortalSelectItem[] = [{ label: scheduleModeLabels.none, value: 'none' }]
    if (hasSessions.value) {
      items.push(
        { label: scheduleModeLabels.same, value: 'same' },
        { label: scheduleModeLabels.shift, value: 'shift' },
      )
    }
    return items
  })

  const offerSelectItems = computed<PortalSelectItem[]>(() => [
    selectItem('Keinen Angebotspreis übernehmen', ''),
    ...offers.value.map((offer) => selectItem(`${offer.title} (${offer.currency})`, offer.id)),
  ])

  const selectedOfferValue = computed(() => options.value.offer_id || EMPTY_SELECT_VALUE)

  function updateOptions(patch: Partial<CopyOptions>) {
    options.value = normalizeCopyOptions(
      { ...options.value, ...patch },
      hasOrganisation.value,
      hasSessions.value,
    )
    errorKind.value = null
  }

  function setTemplateMode(value: unknown) {
    if (value === 'reuse' || value === 'copy' || value === 'blank') {
      updateOptions({ template: value satisfies TemplateMode })
    }
  }

  function setScheduleMode(value: unknown) {
    if (value === 'same' || value === 'shift' || value === 'none') {
      updateOptions({
        schedule: value satisfies ScheduleMode,
        ...(value === 'none' ? { offer_id: null, offer_requirements: false } : {}),
      })
    }
  }

  function setOfferId(value: unknown) {
    const parsed = fromSelectValue(value)
    updateOptions({ offer_id: parsed || null, offer_requirements: false })
  }

  function resetForCourse(course: CourseDetail | undefined) {
    offersController?.abort()
    commandController?.abort()
    offers.value = []
    offersLoading.value = false
    offersError.value = false
    review.value = null
    pending.value = false
    committing.value = false
    errorKind.value = null
    if (course) {
      options.value = defaultCopyOptions(course, courseTitle(course))
    }
  }

  async function loadOffers() {
    const course = opts.course.value
    offersController?.abort()
    if (!course || !opts.open.value || !course.jobs.length || !online.value) {
      offers.value = []
      offersLoading.value = false
      offersError.value = false
      return
    }
    const controller = new AbortController()
    offersController = controller
    const ctx = opts.createContext(controller.signal)
    if (!ctx) return
    offersLoading.value = true
    offersError.value = false
    try {
      const data = await loadCourseReuseOffers(ctx, course.id)
      if (!controller.signal.aborted) offers.value = data
    } catch {
      if (!controller.signal.aborted) {
        offers.value = []
        offersError.value = true
      }
    } finally {
      if (offersController === controller) offersLoading.value = false
    }
  }

  async function execute(commitRevision: string | null) {
    const course = opts.course.value
    if (!course || !online.value || pending.value) return
    const currentOptions = normalizedOptions.value
    if (!canRequestCourseCopyPreview(currentOptions, minFirstDay.value)) return
    const currentSignature = signature.value
    commandController?.abort()
    const controller = new AbortController()
    commandController = controller
    const ctx = opts.createContext(controller.signal)
    if (!ctx) {
      errorKind.value = 'failed'
      return
    }
    pending.value = true
    committing.value = Boolean(commitRevision)
    errorKind.value = null
    try {
      if (commitRevision) {
        const key = requestKey([course.id, commitRevision, currentOptions])
        const courseRunId = await commitCourseCopy(ctx, course.id, currentOptions, commitRevision, key)
        if (!controller.signal.aborted) opts.onCreated(courseRunId)
      } else {
        const result = await previewCourseCopy(ctx, course.id, currentOptions)
        if (!controller.signal.aborted) {
          review.value = { signature: currentSignature, preview: result }
        }
      }
    } catch (error) {
      if (!controller.signal.aborted) {
        const kind = classifyCourseReuseError(error, currentOptions.schedule)
        errorKind.value = kind
        if (kind === 'stale') review.value = null
      }
    } finally {
      if (commandController === controller) {
        pending.value = false
        committing.value = false
      }
    }
  }

  function runPreview() {
    return execute(null)
  }

  function runCommit() {
    if (!preview.value) return Promise.resolve()
    return execute(preview.value.revision)
  }

  watch(
    [() => opts.course.value?.id, opts.open],
    ([, isOpen]) => {
      resetForCourse(opts.course.value)
      if (isOpen && opts.course.value) void loadOffers()
    },
    { immediate: true },
  )

  return {
    online,
    options,
    offers,
    offersLoading,
    offersError,
    hasOrganisation,
    hasSessions,
    minFirstDay,
    preview,
    canPreview,
    pending,
    committing,
    errorKind,
    errorMessage,
    templateModeItems,
    scheduleModeItems,
    offerSelectItems,
    selectedOfferValue,
    updateOptions,
    setTemplateMode,
    setScheduleMode,
    setOfferId,
    loadOffers,
    runPreview,
    runCommit,
  }
}
