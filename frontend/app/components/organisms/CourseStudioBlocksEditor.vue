<script setup lang="ts">
import { computed, shallowRef } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import {
  advancedBlockKindLabels,
  blockKindLabels,
  createAdvancedLessonBlock,
  createLessonBlock,
  maxLessonBlocks,
  maxLessonMaterials,
  normalizeBlockKind,
  type AdvancedLessonBlock,
  type BlockKind,
  type DripScheduleRule,
  type LessonBlock,
} from '~/lib/course-studio-rich'
import type { CourseResource } from '~/lib/course-workspace'
import { validateSafeVideoUrl } from '~/lib/lms-advanced'
import { fromSelectValue, selectItem, type PortalSelectItem } from '~/lib/select-items'

const props = defineProps<{
  lessonId?: string
  blocks?: LessonBlock[]
  advancedBlocks?: AdvancedLessonBlock[]
  drip?: DripScheduleRule
  materialIds?: string[]
  resources: CourseResource[]
  disabled?: boolean
}>()

const emit = defineEmits<{
  'update:blocks': [value: LessonBlock[] | undefined]
  'update:advancedBlocks': [value: AdvancedLessonBlock[]]
  'update:drip': [value: DripScheduleRule | undefined]
  'update:materialIds': [value: string[] | undefined]
}>()

const localAdvanced = shallowRef<Record<string, AdvancedLessonBlock[]>>({})
const localDrip = shallowRef<Record<string, DripScheduleRule | undefined>>({})
const scopeKey = computed(() => props.lessonId ?? 'default')

const blockList = computed(() => props.blocks ?? [])
const advancedList = computed(() => props.advancedBlocks ?? localAdvanced.value[scopeKey.value] ?? [])
const activeDrip = computed(() => props.drip ?? localDrip.value[scopeKey.value])
const selectedMaterials = computed(() => (props.materialIds ?? []).map((id) => id.toLowerCase()))

const kindItems: PortalSelectItem[] = [
  selectItem(blockKindLabels.note, 'note'),
  selectItem(blockKindLabels.practice, 'practice'),
  selectItem(blockKindLabels.checklist, 'checklist'),
]

const materialOptions = computed<PortalSelectItem[]>(() => {
  const byId = new Map<string, string>()
  for (const resource of props.resources) byId.set(resource.id.toLowerCase(), resource.name)
  for (const existing of selectedMaterials.value) {
    if (!byId.has(existing)) byId.set(existing, `Material (${existing.slice(0, 8)})`)
  }
  return Array.from(byId.entries()).map(([id, name]) => selectItem(name, id))
})

function labelForMaterial(id: string): string {
  return materialOptions.value.find((item) => item.value === id)?.label ?? `Material (${id.slice(0, 8)})`
}

function addBlock(kind: BlockKind) {
  if (props.disabled || blockList.value.length >= maxLessonBlocks) return
  emit('update:blocks', [...blockList.value, createLessonBlock(kind)])
}

function updateBlock(index: number, patch: Partial<LessonBlock>) {
  const next = blockList.value.map((item, i) => {
    if (i !== index) return item
    const merged = { ...item, ...patch }
    return normalizeBlockKind(merged, merged.kind)
  })
  emit('update:blocks', next)
}

function moveBlock(index: number, delta: -1 | 1) {
  const target = index + delta
  if (target < 0 || target >= blockList.value.length) return
  const next = [...blockList.value]
  const [item] = next.splice(index, 1)
  if (!item) return
  next.splice(target, 0, item)
  emit('update:blocks', next)
}

function removeBlock(index: number) {
  const next = blockList.value.filter((_, i) => i !== index)
  emit('update:blocks', next.length ? next : undefined)
}

function writeAdvanced(next: AdvancedLessonBlock[]) {
  if (props.advancedBlocks === undefined) {
    localAdvanced.value = { ...localAdvanced.value, [scopeKey.value]: next }
  }
  emit('update:advancedBlocks', next)
}

function addAdvanced(kind: 'video' | 'callout') {
  if (props.disabled || advancedList.value.length >= maxLessonBlocks) return
  writeAdvanced([...advancedList.value, createAdvancedLessonBlock(kind)])
}

function updateAdvanced(index: number, patch: Partial<AdvancedLessonBlock>) {
  writeAdvanced(advancedList.value.map((item, i) => (i === index ? { ...item, ...patch } : item)))
}

function removeAdvanced(index: number) {
  writeAdvanced(advancedList.value.filter((_, i) => i !== index))
}

function setDuration(index: number, raw: unknown) {
  updateAdvanced(index, { duration_seconds: raw === '' ? null : Number(raw) })
}

function updateDrip(patch: Partial<DripScheduleRule>) {
  const merged: DripScheduleRule = { ...activeDrip.value, ...patch }
  const cleaned: DripScheduleRule | undefined =
    merged.unlock_at || (typeof merged.days_after_enrolment === 'number' && merged.days_after_enrolment > 0)
      ? merged
      : undefined
  if (props.drip === undefined) localDrip.value = { ...localDrip.value, [scopeKey.value]: cleaned }
  emit('update:drip', cleaned)
}

function setDripDays(raw: unknown) {
  updateDrip({ days_after_enrolment: raw === '' ? null : Number(raw) })
}

function videoUrlError(url?: string): string | undefined {
  if (!url?.trim()) return undefined
  return validateSafeVideoUrl(url) ? undefined : 'Nur HTTPS-, lokale oder relative Videopfade erlaubt.'
}

function setMaterials(values: unknown) {
  if (!Array.isArray(values)) return
  const unique = Array.from(
    new Set(
      values
        .map((item) => (typeof item === 'string' ? item.toLowerCase() : fromSelectValue(item).toLowerCase()))
        .filter(Boolean),
    ),
  ).slice(0, maxLessonMaterials)
  emit('update:materialIds', unique.length ? unique : undefined)
}

function removeMaterial(id: string) {
  const next = selectedMaterials.value.filter((item) => item !== id)
  emit('update:materialIds', next.length ? next : undefined)
}
</script>
<template>
  <div class="grid min-w-0 gap-4">
    <section class="grid min-w-0 gap-2" aria-label="Strukturierte Lernblöcke">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <span class="text-sm font-medium">Lernblöcke ({{ blockList.length }} / {{ maxLessonBlocks }})</span>
        <div class="flex flex-wrap gap-1.5">
          <UButton
            v-for="kind in ['note', 'practice', 'checklist'] as const"
            :key="kind"
            size="xs"
            color="neutral"
            variant="outline"
            icon="i-lucide-plus"
            :disabled="disabled || blockList.length >= maxLessonBlocks"
            @click="addBlock(kind)"
            >{{ blockKindLabels[kind] }}</UButton
          >
        </div>
      </div>
      <div
        v-for="(block, idx) in blockList"
        :key="block.id"
        class="grid min-w-0 gap-2 rounded-xl border border-default bg-elevated p-3"
      >
        <div class="flex flex-wrap items-center justify-between gap-2">
          <USelect
            :model-value="block.kind"
            :items="kindItems"
            value-key="value"
            label-key="label"
            aria-label="Blocktyp"
            size="xs"
            class="w-40"
            :disabled="disabled"
            @update:model-value="updateBlock(idx, { kind: (fromSelectValue($event) || 'note') as BlockKind })"
          />
          <div class="flex items-center gap-1">
            <UButton
              size="xs"
              color="neutral"
              variant="ghost"
              icon="i-lucide-arrow-up"
              aria-label="Block nach oben"
              :disabled="disabled || idx === 0"
              @click="moveBlock(idx, -1)"
            />
            <UButton
              size="xs"
              color="neutral"
              variant="ghost"
              icon="i-lucide-arrow-down"
              aria-label="Block nach unten"
              :disabled="disabled || idx === blockList.length - 1"
              @click="moveBlock(idx, 1)"
            />
            <UButton
              size="xs"
              color="error"
              variant="ghost"
              icon="i-lucide-trash-2"
              aria-label="Block entfernen"
              :disabled="disabled"
              @click="removeBlock(idx)"
            />
          </div>
        </div>
        <UFormField label="Titel">
          <UInput
            :model-value="block.title"
            maxlength="120"
            class="w-full"
            :disabled="disabled"
            @update:model-value="updateBlock(idx, { title: String($event ?? '') })"
          />
        </UFormField>
        <UFormField label="Text">
          <UTextarea
            :model-value="block.text"
            :rows="2"
            maxlength="4000"
            class="w-full"
            :disabled="disabled"
            @update:model-value="updateBlock(idx, { text: String($event ?? '') })"
          />
        </UFormField>
        <UFormField v-if="block.kind === 'practice'" label="Musterlösung (optional)">
          <UTextarea
            :model-value="block.answer ?? ''"
            :rows="2"
            maxlength="4000"
            class="w-full"
            :disabled="disabled"
            @update:model-value="updateBlock(idx, { answer: String($event ?? '') })"
          />
        </UFormField>
      </div>
    </section>
    <section class="grid min-w-0 gap-2" aria-label="Medien- und Hervorhebungsblöcke">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <span class="text-sm font-medium">
          Video &amp; Hervorhebungen ({{ advancedList.length }} / {{ maxLessonBlocks }})
        </span>
        <div class="flex flex-wrap gap-1.5">
          <UButton
            v-for="kind in ['video', 'callout'] as const"
            :key="kind"
            size="xs"
            color="neutral"
            variant="outline"
            :icon="kind === 'video' ? 'i-lucide-play-circle' : 'i-lucide-sparkles'"
            :disabled="disabled || advancedList.length >= maxLessonBlocks"
            @click="addAdvanced(kind)"
            >{{ advancedBlockKindLabels[kind] }}</UButton
          >
        </div>
      </div>
      <div
        v-for="(item, idx) in advancedList"
        :key="item.id"
        class="grid min-w-0 gap-2 rounded-xl border border-default bg-elevated p-3"
      >
        <div class="flex items-center justify-between gap-2">
          <UBadge color="neutral" variant="subtle">{{ advancedBlockKindLabels[item.kind] }}</UBadge>
          <UButton
            size="xs"
            color="error"
            variant="ghost"
            icon="i-lucide-trash-2"
            aria-label="Block entfernen"
            :disabled="disabled"
            @click="removeAdvanced(idx)"
          />
        </div>
        <UFormField label="Titel">
          <UInput
            :model-value="item.title"
            maxlength="120"
            class="w-full"
            :disabled="disabled"
            @update:model-value="updateAdvanced(idx, { title: String($event ?? '') })"
          />
        </UFormField>
        <div v-if="item.kind === 'video'" class="grid gap-2 sm:grid-cols-[1fr_10rem]">
          <UFormField label="Video-URL" :error="videoUrlError(item.url)">
            <UInput
              :model-value="item.url ?? ''"
              placeholder="https://cdn.example.org/lesson.mp4"
              class="w-full"
              :disabled="disabled"
              @update:model-value="updateAdvanced(idx, { url: String($event ?? '') })"
            />
          </UFormField>
          <UFormField label="Dauer (Sek.)">
            <UInput
              :model-value="item.duration_seconds === undefined ? '' : String(item.duration_seconds)"
              type="number"
              min="0"
              max="86400"
              class="w-full"
              :disabled="disabled"
              @update:model-value="setDuration(idx, $event)"
            />
          </UFormField>
        </div>
        <UFormField :label="item.kind === 'video' ? 'Beschreibung (optional)' : 'Hervorgehobener Text'">
          <UTextarea
            :model-value="item.text"
            :rows="2"
            maxlength="4000"
            class="w-full"
            :disabled="disabled"
            @update:model-value="updateAdvanced(idx, { text: String($event ?? '') })"
          />
        </UFormField>
      </div>
      <PortalDisclosure label="Drip-Zeitplan (optional)">
        <div class="mt-2 grid gap-2 sm:grid-cols-2">
          <UFormField label="Freigabedatum">
            <UInput
              :model-value="activeDrip?.unlock_at ?? ''"
              type="date"
              class="w-full"
              :disabled="disabled"
              @update:model-value="updateDrip({ unlock_at: String($event ?? '') || null })"
            />
          </UFormField>
          <UFormField label="Tage nach Einschreibung">
            <UInput
              :model-value="
                activeDrip?.days_after_enrolment == null ? '' : String(activeDrip.days_after_enrolment)
              "
              type="number"
              min="0"
              max="3650"
              class="w-full"
              :disabled="disabled"
              @update:model-value="setDripDays($event)"
            />
          </UFormField>
        </div>
      </PortalDisclosure>
    </section>
    <section class="grid min-w-0 gap-2" aria-label="Verknüpfte Kursmaterialien">
      <span class="text-sm font-medium">
        Kursmaterialien ({{ selectedMaterials.length }} / {{ maxLessonMaterials }})
      </span>
      <USelectMenu
        v-if="materialOptions.length"
        :model-value="selectedMaterials"
        :items="materialOptions"
        value-key="value"
        label-key="label"
        multiple
        placeholder="Materialien auswählen …"
        class="w-full"
        :disabled="disabled"
        @update:model-value="setMaterials"
      />
      <p v-else class="text-xs text-muted">Keine hochgeladenen Kursmaterialien vorhanden.</p>
      <div v-if="selectedMaterials.length" class="flex flex-wrap gap-1.5">
        <UBadge
          v-for="id in selectedMaterials"
          :key="id"
          color="neutral"
          variant="subtle"
          class="flex items-center gap-1"
        >
          <span class="max-w-52 truncate">{{ labelForMaterial(id) }}</span>
          <UButton
            size="xs"
            color="neutral"
            variant="link"
            icon="i-lucide-x"
            class="p-0"
            aria-label="Material entfernen"
            :disabled="disabled"
            @click="removeMaterial(id)"
          />
        </UBadge>
      </div>
    </section>
  </div>
</template>
