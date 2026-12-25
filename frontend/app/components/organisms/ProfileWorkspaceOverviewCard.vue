<script setup lang="ts">
import ProgressRing from '~/components/atoms/ProgressRing.vue'
import { portalCardClass } from '~/lib/tones'

defineProps<{
  displayName: string
  email?: string
  avatarUrl?: string | null
  initials: string
  isOperational: boolean
  roles?: string[]
  roleLabels: Record<string, string>
  completeness: {
    percent: number
    checks: { label: string; complete: boolean }[]
    missing: string[]
  }
  overviewLabel: string
  editAvatarLabel: string
  avatarAlt: string
  completenessLabel: string
  stillOpenLabel: string
  completedLabel: string
}>()

const emit = defineEmits<{ editAvatar: [] }>()
</script>

<template>
  <UCard
    :class="
      portalCardClass({
        accent: completeness.percent === 100 ? 'mint' : 'blue',
        surface: 'tinted',
      })
    "
    :ui="{ body: 'grid gap-4 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-center' }"
    :aria-label="overviewLabel"
  >
    <div class="flex min-w-0 items-center gap-4">
      <UButton
        v-if="isOperational"
        type="button"
        color="neutral"
        variant="ghost"
        class="group relative size-20 shrink-0 overflow-hidden rounded-full border-2 border-hairline bg-surface-muted p-0 shadow-sm hover:border-primary"
        :aria-label="editAvatarLabel"
        @click="emit('editAvatar')"
      >
        <img v-if="avatarUrl" :src="avatarUrl" :alt="avatarAlt" class="size-full object-cover" />
        <span
          v-else
          class="grid size-full place-items-center bg-tone/15 font-display text-xl font-semibold text-tone"
        >
          {{ initials }}
        </span>
        <span
          class="absolute inset-x-0 bottom-0 grid place-items-center bg-default/80 py-1 text-default transition-opacity sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-visible:opacity-100"
        >
          <UIcon name="i-lucide-camera" class="size-3.5" aria-hidden="true" />
        </span>
      </UButton>
      <span
        v-else
        class="grid size-20 shrink-0 place-items-center overflow-hidden rounded-full border-2 border-hairline bg-tone/15 font-display text-xl font-semibold text-tone shadow-sm"
        aria-hidden="true"
      >
        {{ initials }}
      </span>
      <div class="grid min-w-0 gap-1.5">
        <h3 class="truncate font-display text-xl font-semibold tracking-tight">{{ displayName }}</h3>
        <p v-if="email" class="truncate text-sm text-muted">{{ email }}</p>
        <div v-if="roles?.length" class="flex flex-wrap gap-1.5">
          <UBadge
            v-for="role in roles"
            :key="role"
            :color="completeness.percent === 100 ? 'success' : 'primary'"
            variant="soft"
          >
            {{ roleLabels[role] ?? role }}
          </UBadge>
        </div>
        <div class="flex flex-wrap items-center gap-1.5 pt-1">
          <UBadge
            v-for="item in completeness.checks"
            :key="item.label"
            :color="item.complete ? 'success' : 'warning'"
            variant="soft"
            :icon="item.complete ? 'i-lucide-circle-check' : 'i-lucide-circle-dashed'"
            class="tabular-nums"
          >
            {{ item.label }}
          </UBadge>
        </div>
      </div>
    </div>
    <div class="flex items-center gap-3 sm:flex-col sm:items-end sm:gap-1.5">
      <ProgressRing
        :value="completeness.percent"
        :label="completenessLabel"
        :stroke-class="completeness.percent === 100 ? 'stroke-success' : 'stroke-primary'"
        size="md"
      />
      <span class="max-w-44 text-xs text-muted sm:text-right">
        {{
          completeness.missing.length
            ? `${stillOpenLabel} ${completeness.missing.join(', ')}`
            : completedLabel
        }}
      </span>
    </div>
  </UCard>
</template>
