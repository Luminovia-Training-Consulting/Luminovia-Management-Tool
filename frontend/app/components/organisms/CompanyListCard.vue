<script setup lang="ts">
import type { DropdownMenuItem } from '@nuxt/ui'
import { computed } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { companyInitials, type Company } from '~/lib/company-directory'
import { getNumberFormatter } from '~/lib/format-cache'
import { portalCardClass } from '~/lib/tones'
import { cn } from '~/lib/utils'

interface SummaryMetric {
  key: string
  label: string
  value: string
  icon: string
}

const props = defineProps<{
  filtered: Company[]
  totalLoaded: number
  selectedId?: string
  selectedIds?: readonly string[]
  selectedSet?: ReadonlySet<string>
  selectable?: boolean
  busy?: boolean
  canDelete?: boolean
  loading: boolean
  failure?: 'unavailable' | 'denied'
  more: boolean
}>()

const emit = defineEmits<{
  select: [company: Company]
  edit: [company: Company]
  'toggle-block': [company: Company]
  delete: [company: Company]
  'toggle-select': [id: string, checked: boolean]
  retry: []
  'load-more': []
}>()

const countFormatter = getNumberFormatter('de-DE', {})
const maxVisibleTags = 4

const activeSelectedSet = computed<ReadonlySet<string>>(
  () => props.selectedSet ?? new Set(props.selectedIds ?? []),
)

function isSelected(id: string): boolean {
  return activeSelectedSet.value.has(id)
}

function metaLine(company: Company): string {
  return [company.city, company.country, company.industry].filter(Boolean).join(' · ')
}

function primaryContactText(company: Company): string {
  const name = company.primary_contact_name?.trim()
  const email = company.primary_contact_email?.trim()
  if (name && email) return `${name} · ${email}`
  return name || email || ''
}

function summaryItems(company: Company): SummaryMetric[] {
  const items: SummaryMetric[] = []
  if (company.contact_count !== undefined) {
    items.push({
      key: 'contacts',
      label: 'Kontakte',
      value: countFormatter.format(company.contact_count),
      icon: 'i-lucide-users',
    })
  }
  if (company.member_count !== undefined) {
    items.push({
      key: 'members',
      label: 'Mitarbeitende',
      value: countFormatter.format(company.member_count),
      icon: 'i-lucide-user-check',
    })
  }
  if (company.active_course_count !== undefined) {
    items.push({
      key: 'courses',
      label: 'Kurse',
      value: countFormatter.format(company.active_course_count),
      icon: 'i-lucide-book-open',
    })
  }
  if (company.active_order_count !== undefined) {
    items.push({
      key: 'orders',
      label: 'Aufträge',
      value: countFormatter.format(company.active_order_count),
      icon: 'i-lucide-briefcase',
    })
  }
  if (company.active_contract_count !== undefined) {
    items.push({
      key: 'contracts',
      label: 'Verträge',
      value: countFormatter.format(company.active_contract_count),
      icon: 'i-lucide-file-signature',
    })
  }
  return items
}

function quickActionsFor(company: Company): DropdownMenuItem[][] {
  const primaryGroup: DropdownMenuItem[] = [
    {
      label: 'Öffnen',
      icon: 'i-lucide-external-link',
      disabled: props.busy,
      onSelect: () => emit('select', company),
    },
    {
      label: 'Bearbeiten',
      icon: 'i-lucide-pencil',
      disabled: props.busy,
      onSelect: () => emit('edit', company),
    },
    {
      label: company.archived_at ? 'Entsperren' : 'Sperren',
      icon: company.archived_at ? 'i-lucide-circle-check' : 'i-lucide-ban',
      color: company.archived_at ? undefined : 'error',
      disabled: props.busy,
      onSelect: () => emit('toggle-block', company),
    },
  ]
  if (!props.canDelete) return [primaryGroup]
  return [
    primaryGroup,
    [
      {
        label: 'Endgültig löschen',
        icon: 'i-lucide-trash-2',
        color: 'error',
        disabled: props.busy,
        onSelect: () => emit('delete', company),
      },
    ],
  ]
}
</script>

<template>
  <section class="min-w-0 space-y-4" aria-label="Unternehmenskacheln">
    <slot name="header-actions" />
    <header class="flex flex-wrap items-center justify-between gap-2 px-1">
      <h3 class="font-display text-base font-semibold">Geladene Unternehmen</h3>
      <span class="text-xs text-muted-foreground tabular-nums" aria-live="polite">
        {{ filtered.length }} von {{ totalLoaded }} geladen
      </span>
    </header>
    <ul v-if="filtered.length" class="grid grid-cols-1 gap-4 md:grid-cols-2 xl:grid-cols-3">
      <UCard
        v-for="company in filtered"
        :key="company.id"
        as="li"
        :class="
          cn(
            'list-row-virtual relative flex h-full min-w-0 flex-col',
            portalCardClass({ accent: company.archived_at ? 'none' : 'mint', interactive: true }),
            company.archived_at &&
              'border-t-[3px] border-danger/35 border-t-danger bg-danger/5 hover:border-danger/50',
            selectedId === company.id && 'ring-2 ring-primary/40',
            isSelected(company.id) &&
              (company.archived_at ? 'ring-2 ring-primary/60' : 'bg-primary/5 ring-2 ring-primary/50'),
          )
        "
        :ui="{ body: 'flex h-full min-w-0 flex-1 flex-col gap-3 p-4 sm:p-4' }"
      >
        <div class="flex min-w-0 items-start gap-2">
          <UCheckbox
            v-if="selectable"
            class="mt-2 shrink-0"
            :model-value="isSelected(company.id)"
            :disabled="busy"
            :aria-label="company.name + ' auswählen'"
            @update:model-value="emit('toggle-select', company.id, $event === true)"
          />
          <UButton
            color="neutral"
            variant="ghost"
            :aria-expanded="selectedId === company.id"
            :class="
              cn(
                'h-auto min-w-0 flex-1 items-start justify-start gap-3 rounded-xl p-1 text-left whitespace-normal hover:bg-transparent',
                company.archived_at && 'bg-danger/5 hover:bg-danger/10',
              )
            "
            @click="emit('select', company)"
          >
            <UAvatar
              :text="companyInitials(company.name)"
              size="md"
              class="mt-0.5 shrink-0 font-display font-semibold"
              aria-hidden="true"
            />
            <span class="grid min-w-0 flex-1 gap-1">
              <span class="flex flex-wrap items-center gap-1.5">
                <strong class="font-display text-base leading-snug font-semibold wrap-anywhere">
                  {{ company.name }}
                </strong>
                <UBadge :color="company.archived_at ? 'error' : 'success'" variant="subtle">
                  {{ company.archived_at ? 'Gesperrt' : 'Aktiv' }}
                </UBadge>
                <UBadge v-if="company.lms_enabled === true" color="info" variant="subtle">LMS</UBadge>
                <UBadge
                  v-else-if="company.lms_enabled === false"
                  color="neutral"
                  variant="outline"
                  class="text-muted-foreground"
                  >Kein LMS</UBadge
                >
              </span>
              <span v-if="metaLine(company)" class="text-xs font-normal text-muted-foreground wrap-anywhere">
                {{ metaLine(company) }}
              </span>
            </span>
          </UButton>
          <UDropdownMenu
            :items="quickActionsFor(company)"
            :content="{ align: 'end', side: 'bottom', sideOffset: 6 }"
          >
            <UButton
              type="button"
              color="neutral"
              variant="ghost"
              size="sm"
              square
              icon="i-lucide-ellipsis"
              class="mt-0.5 size-9 min-h-9 shrink-0 rounded-full"
              :disabled="busy"
              :aria-label="'Aktionen für ' + company.name"
            />
          </UDropdownMenu>
        </div>

        <p
          v-if="primaryContactText(company)"
          class="flex min-w-0 items-center gap-1.5 text-xs text-muted-foreground wrap-anywhere"
        >
          <UIcon name="i-lucide-user-round" class="size-3.5 shrink-0" aria-hidden="true" />
          <span class="min-w-0 wrap-anywhere">{{ primaryContactText(company) }}</span>
        </p>

        <dl v-if="summaryItems(company).length" class="grid grid-cols-2 gap-2 sm:grid-cols-3">
          <div
            v-for="item in summaryItems(company)"
            :key="item.key"
            class="flex min-w-0 items-center gap-1.5 rounded-lg border border-hairline/70 bg-surface-muted/40 px-2.5 py-1.5"
          >
            <UIcon :name="item.icon" class="size-3.5 shrink-0 text-muted-foreground" aria-hidden="true" />
            <div class="min-w-0 leading-tight">
              <dd class="text-xs font-semibold text-foreground tabular-nums">{{ item.value }}</dd>
              <dt class="truncate text-[11px] text-muted-foreground">{{ item.label }}</dt>
            </div>
          </div>
        </dl>

        <div v-if="company.tags.length" class="mt-auto flex flex-wrap items-center gap-1.5 pt-1">
          <UBadge
            v-for="tag in company.tags.slice(0, maxVisibleTags)"
            :key="tag"
            color="neutral"
            variant="outline"
            class="wrap-anywhere"
          >
            {{ tag }}
          </UBadge>
          <UBadge
            v-if="company.tags.length > maxVisibleTags"
            color="neutral"
            variant="soft"
            :title="company.tags.slice(maxVisibleTags).join(', ')"
          >
            +{{ company.tags.length - maxVisibleTags }}
          </UBadge>
        </div>
      </UCard>
    </ul>
    <AsyncState v-if="loading" state="loading" />
    <AsyncState v-else-if="failure" :state="failure" @retry="emit('retry')" />
    <AsyncState v-else-if="!filtered.length" state="empty" message="Keine passenden Unternehmen geladen." />
    <InfiniteSentinel v-if="more && !loading && !failure" @visible="emit('load-more')" />
  </section>
</template>
