<script setup lang="ts">
import {
  Ban,
  BookOpen,
  Briefcase,
  CheckCircle2,
  ExternalLink,
  FileSignature,
  MoreHorizontal,
  Pencil,
  Trash2,
  UserCheck,
  UserRound,
  Users,
} from 'lucide-vue-next'
import { computed, type Component } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Avatar from '~/components/ui/Avatar.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import DropdownMenu, { type MenuActionItem } from '~/components/ui/DropdownMenu.vue'
import { companyInitials, type Company } from '~/lib/company-directory'
import { getNumberFormatter } from '~/lib/format-cache'
import { cn } from '~/lib/utils'

interface SummaryMetric {
  key: string
  label: string
  value: string
  icon: Component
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
      icon: Users,
    })
  }
  if (company.member_count !== undefined) {
    items.push({
      key: 'members',
      label: 'Mitarbeitende',
      value: countFormatter.format(company.member_count),
      icon: UserCheck,
    })
  }
  if (company.active_course_count !== undefined) {
    items.push({
      key: 'courses',
      label: 'Kurse',
      value: countFormatter.format(company.active_course_count),
      icon: BookOpen,
    })
  }
  if (company.active_order_count !== undefined) {
    items.push({
      key: 'orders',
      label: 'Aufträge',
      value: countFormatter.format(company.active_order_count),
      icon: Briefcase,
    })
  }
  if (company.active_contract_count !== undefined) {
    items.push({
      key: 'contracts',
      label: 'Verträge',
      value: countFormatter.format(company.active_contract_count),
      icon: FileSignature,
    })
  }
  return items
}

function quickActionsFor(company: Company): MenuActionItem[] {
  const items: MenuActionItem[] = [
    { key: 'open', label: 'Öffnen', icon: ExternalLink, disabled: props.busy },
    { key: 'edit', label: 'Bearbeiten', icon: Pencil, disabled: props.busy },
    {
      key: 'toggle-block',
      label: company.archived_at ? 'Entsperren' : 'Sperren',
      icon: company.archived_at ? CheckCircle2 : Ban,
      destructive: !company.archived_at,
      disabled: props.busy,
    },
  ]
  if (props.canDelete) {
    items.push({
      key: 'delete',
      label: 'Endgültig löschen',
      icon: Trash2,
      destructive: true,
      separatorBefore: true,
      disabled: props.busy,
    })
  }
  return items
}

function onQuickAction(company: Company, key: string) {
  if (key === 'open') emit('select', company)
  else if (key === 'edit') emit('edit', company)
  else if (key === 'toggle-block') emit('toggle-block', company)
  else if (key === 'delete') emit('delete', company)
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
      <Card
        v-for="company in filtered"
        :key="company.id"
        as="li"
        :accent="company.archived_at ? 'none' : 'mint'"
        interactive
        :class="
          cn(
            'list-row-virtual relative flex h-full min-w-0 flex-col gap-3 rounded-2xl p-4',
            company.archived_at &&
              'border-t-[3px] border-danger/35 border-t-danger bg-danger/5 hover:border-danger/50',
            selectedId === company.id && 'ring-2 ring-primary/40',
            isSelected(company.id) &&
              (company.archived_at ? 'ring-2 ring-primary/60' : 'bg-primary/5 ring-2 ring-primary/50'),
          )
        "
      >
        <div class="flex min-w-0 items-start gap-2">
          <Checkbox
            v-if="selectable"
            class="mt-2 shrink-0"
            :model-value="isSelected(company.id)"
            :disabled="busy"
            :aria-label="company.name + ' auswählen'"
            @update:model-value="emit('toggle-select', company.id, Boolean($event))"
          />
          <Button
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
            <Avatar
              :fallback="companyInitials(company.name)"
              size="default"
              class="mt-0.5 shrink-0 font-display font-semibold"
              aria-hidden="true"
            />
            <span class="grid min-w-0 flex-1 gap-1">
              <span class="flex flex-wrap items-center gap-1.5">
                <strong class="font-display text-base leading-snug font-semibold wrap-anywhere">
                  {{ company.name }}
                </strong>
                <Badge :variant="company.archived_at ? 'destructive' : 'success'">
                  {{ company.archived_at ? 'Gesperrt' : 'Aktiv' }}
                </Badge>
                <Badge v-if="company.lms_enabled === true" variant="info">LMS</Badge>
                <Badge v-else-if="company.lms_enabled === false" variant="neutral">Kein LMS</Badge>
              </span>
              <span v-if="metaLine(company)" class="text-xs font-normal text-muted-foreground wrap-anywhere">
                {{ metaLine(company) }}
              </span>
            </span>
          </Button>
          <DropdownMenu
            :items="quickActionsFor(company)"
            align="end"
            @select="onQuickAction(company, $event)"
          >
            <template #trigger>
              <Button
                type="button"
                variant="ghost"
                size="icon-sm"
                shape="pill"
                class="mt-0.5 shrink-0"
                :disabled="busy"
                :aria-label="'Aktionen für ' + company.name"
              >
                <MoreHorizontal class="size-4" aria-hidden="true" />
              </Button>
            </template>
          </DropdownMenu>
        </div>

        <p
          v-if="primaryContactText(company)"
          class="flex min-w-0 items-center gap-1.5 text-xs text-muted-foreground wrap-anywhere"
        >
          <UserRound class="size-3.5 shrink-0" aria-hidden="true" />
          <span class="min-w-0 wrap-anywhere">{{ primaryContactText(company) }}</span>
        </p>

        <dl v-if="summaryItems(company).length" class="grid grid-cols-2 gap-2 sm:grid-cols-3">
          <div
            v-for="item in summaryItems(company)"
            :key="item.key"
            class="flex min-w-0 items-center gap-1.5 rounded-lg border border-hairline/70 bg-surface-muted/40 px-2.5 py-1.5"
          >
            <component :is="item.icon" class="size-3.5 shrink-0 text-muted-foreground" aria-hidden="true" />
            <div class="min-w-0 leading-tight">
              <dd class="text-xs font-semibold text-foreground tabular-nums">{{ item.value }}</dd>
              <dt class="truncate text-[11px] text-muted-foreground">{{ item.label }}</dt>
            </div>
          </div>
        </dl>

        <div v-if="company.tags.length" class="mt-auto flex flex-wrap items-center gap-1.5 pt-1">
          <Badge
            v-for="tag in company.tags.slice(0, maxVisibleTags)"
            :key="tag"
            variant="outline"
            class="wrap-anywhere"
          >
            {{ tag }}
          </Badge>
          <Badge
            v-if="company.tags.length > maxVisibleTags"
            variant="secondary"
            :title="company.tags.slice(maxVisibleTags).join(', ')"
          >
            +{{ company.tags.length - maxVisibleTags }}
          </Badge>
        </div>
      </Card>
    </ul>
    <AsyncState v-if="loading" state="loading" />
    <AsyncState v-else-if="failure" :state="failure" @retry="emit('retry')" />
    <AsyncState v-else-if="!filtered.length" state="empty" message="Keine passenden Unternehmen geladen." />
    <InfiniteSentinel v-if="more && !loading && !failure" @visible="emit('load-more')" />
  </section>
</template>
