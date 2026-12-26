<script setup lang="ts">
import { computed, ref } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { lessonText, type Lesson } from '~/lib/course-studio'
import { advancedBlockKindLabels, type AdvancedLessonBlock } from '~/lib/course-studio-rich'
import { evaluateDripUnlock, validateSafeVideoUrl, type DripScheduleRule } from '~/lib/lms-advanced'

const props = defineProps<{
  lesson: Lesson
  bodyMarkdown?: string
  advancedBlocks?: readonly AdvancedLessonBlock[]
  drip?: DripScheduleRule | null
  enrolledAt?: string | null
}>()

const open = defineModel<boolean>('open', { default: false })
const checklistState = ref<Record<string, boolean>>({})

const displayBody = computed(() =>
  props.bodyMarkdown !== undefined && props.bodyMarkdown.trim().length > 0
    ? props.bodyMarkdown
    : lessonText(props.lesson.body),
)

const resolvedAdvancedBlocks = computed(() => props.advancedBlocks ?? props.lesson.advanced_blocks ?? [])
const resolvedDrip = computed(() => (props.drip !== undefined ? props.drip : props.lesson.drip) ?? null)
const dripStatus = computed(() => evaluateDripUnlock(resolvedDrip.value, { enrolledAt: props.enrolledAt }))

const dripBadgeLabel = computed(() => {
  const rule = resolvedDrip.value
  if (!rule || (!rule.unlock_at && !rule.days_after_enrolment && !rule.prerequisite_lesson_id)) return ''
  if (dripStatus.value.unlocked) return 'Sofort verfügbar'
  if (dripStatus.value.unlockOn) {
    return `Freigabe am ${dripStatus.value.unlockOn} (${dripStatus.value.daysRemaining} T.)`
  }
  return 'Voraussetzung offen'
})

function formatDuration(secs?: number | null): string {
  if (!secs || !Number.isFinite(secs) || secs <= 0) return ''
  const mins = Math.floor(secs / 60)
  const rem = Math.floor(secs % 60)
  return `${mins}:${String(rem).padStart(2, '0')} Min.`
}

function safeVideoFor(block: AdvancedLessonBlock): string | null {
  return validateSafeVideoUrl(block.url ?? '')
}
</script>
<template>
  <UModal v-model:open="open" :ui="{ content: 'max-w-2xl' }">
    <template #header>
      <div class="flex min-w-0 flex-1 flex-wrap items-center justify-between gap-2">
        <div class="grid min-w-0 gap-0.5">
          <span class="text-xs font-medium text-muted">Lernenden-Vorschau</span>
          <h3 class="font-display truncate text-lg font-semibold text-default">
            {{ lesson.title || 'Unbenannte Lektion' }}
          </h3>
        </div>
        <div class="flex flex-wrap items-center gap-1.5">
          <UBadge color="neutral" variant="outline">{{ lesson.duration_minutes }} Min.</UBadge>
          <UBadge v-if="dripBadgeLabel" :color="dripStatus.unlocked ? 'success' : 'warning'" variant="subtle">
            {{ dripBadgeLabel }}
          </UBadge>
        </div>
      </div>
    </template>

    <template #body>
      <div class="grid min-w-0 gap-4 text-sm">
        <div
          v-if="lesson.objectives"
          class="rounded-lg border border-default bg-elevated p-3 text-muted whitespace-pre-wrap"
        >
          <p class="mb-1 text-xs font-semibold text-default">Lernziele</p>
          <p>{{ lesson.objectives }}</p>
        </div>

        <p v-if="displayBody" class="whitespace-pre-wrap text-default">{{ displayBody }}</p>
        <p v-else class="text-muted">Noch kein Lektionsinhalt vorhanden.</p>

        <div v-if="lesson.blocks?.length" class="grid gap-2">
          <div
            v-for="block in lesson.blocks"
            :key="block.id"
            class="grid gap-2 rounded-lg border border-default bg-elevated p-3"
          >
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span class="font-medium text-default">{{ block.title }}</span>
              <UBadge color="neutral" variant="subtle">{{ advancedBlockKindLabels[block.kind] }}</UBadge>
            </div>
            <UCheckbox
              v-if="block.kind === 'checklist'"
              :model-value="Boolean(checklistState[block.id])"
              :label="block.text || 'Checklistenpunkt'"
              @update:model-value="checklistState[block.id] = $event === true"
            />
            <p v-else class="whitespace-pre-wrap text-default">{{ block.text }}</p>
            <PortalDisclosure v-if="block.kind === 'practice' && block.answer" label="Musterlösung anzeigen">
              <p class="whitespace-pre-wrap text-muted">{{ block.answer }}</p>
            </PortalDisclosure>
          </div>
        </div>

        <div v-if="resolvedAdvancedBlocks.length" class="grid gap-2">
          <template v-for="block in resolvedAdvancedBlocks" :key="block.id">
            <div
              v-if="block.kind === 'callout'"
              class="grid gap-1 rounded-lg border border-default border-l-4 border-l-primary bg-elevated p-3"
            >
              <div class="flex items-center gap-1.5 font-medium text-default">
                <UIcon name="i-lucide-sparkles" class="size-4 text-primary" aria-hidden="true" />
                <span>{{ block.title }}</span>
              </div>
              <p class="whitespace-pre-wrap text-default">{{ block.text }}</p>
            </div>
            <div v-else class="grid gap-2 rounded-lg border border-default bg-elevated p-3">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex items-center gap-1.5 font-medium text-default">
                  <UIcon name="i-lucide-play-circle" class="size-4 text-primary" aria-hidden="true" />
                  <span>{{ block.title }}</span>
                </div>
                <UBadge v-if="formatDuration(block.duration_seconds)" color="neutral" variant="outline">
                  {{ formatDuration(block.duration_seconds) }}
                </UBadge>
              </div>
              <UAlert
                v-if="block.url && !safeVideoFor(block)"
                color="error"
                variant="subtle"
                role="alert"
                description="Die Video-URL ist unsicher oder ungültig und wird in der Vorschau blockiert."
              />
              <div
                v-else-if="safeVideoFor(block)"
                class="flex items-center gap-2 rounded-md border border-default bg-default p-3 text-xs"
              >
                <UIcon name="i-lucide-film" class="size-4 shrink-0 text-primary" aria-hidden="true" />
                <span class="truncate">{{ safeVideoFor(block) }}</span>
              </div>
              <p v-else class="text-xs text-muted">Video-Platzhalter (noch keine URL hinterlegt).</p>
              <p v-if="block.text" class="whitespace-pre-wrap text-muted">{{ block.text }}</p>
            </div>
          </template>
        </div>
      </div>
    </template>

    <template #footer>
      <div class="flex w-full justify-end">
        <UButton color="neutral" variant="outline" @click="open = false">Schließen</UButton>
      </div>
    </template>
  </UModal>
</template>
