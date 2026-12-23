<script setup lang="ts">
import { Building2, ChevronRight } from 'lucide-vue-next'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import type { Company } from '~/lib/company-directory'
import { cn } from '~/lib/utils'

defineProps<{
  filtered: Company[]
  totalLoaded: number
  selectedId?: string
  selectedIds?: readonly string[]
  selectable?: boolean
  busy?: boolean
  loading: boolean
  failure?: 'unavailable' | 'denied'
  more: boolean
}>()

defineEmits<{
  select: [company: Company]
  'toggle-select': [id: string, checked: boolean]
  retry: []
  'load-more': []
}>()
</script>

<template>
  <Card accent="mint" class="min-w-0 space-y-3 rounded-2xl">
    <slot name="header-actions" />
    <header class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-display text-base font-semibold">Geladene Unternehmen</h3>
      <span class="text-xs text-muted-foreground tabular-nums" aria-live="polite"
        >{{ filtered.length }} von {{ totalLoaded }} geladen</span
      >
    </header>
    <ul class="divide-y divide-hairline/80">
      <li v-for="company in filtered" :key="company.id" class="list-row-virtual flex items-center gap-2">
        <Checkbox
          v-if="selectable"
          class="shrink-0 pl-1"
          :model-value="Boolean(selectedIds?.includes(company.id))"
          :disabled="busy"
          :aria-label="company.name + ' auswählen'"
          @update:model-value="$emit('toggle-select', company.id, Boolean($event))"
        />
        <Button
          variant="ghost"
          :aria-expanded="selectedId === company.id"
          :class="
            cn(
              'min-w-0 flex-1 justify-start gap-3 px-3 py-4 text-left whitespace-normal',
              company.archived_at && 'bg-danger/5 hover:bg-danger/10',
              selectedId === company.id &&
                (company.archived_at ? 'ring-1 ring-inset ring-primary/30' : 'bg-primary/5'),
            )
          "
          @click="$emit('select', company)"
        >
          <Building2 class="shrink-0 text-muted-foreground" aria-hidden="true" />
          <span class="grid min-w-0 flex-1 gap-1">
            <strong class="font-semibold wrap-anywhere">{{ company.name }}</strong>
            <span class="text-xs font-normal text-muted-foreground wrap-anywhere">{{
              [company.city, company.country, company.industry].filter(Boolean).join(' · ')
            }}</span>
          </span>
          <Badge v-if="company.archived_at" variant="destructive">Gesperrt</Badge>
          <ChevronRight class="shrink-0 text-muted-foreground" aria-hidden="true" />
        </Button>
      </li>
    </ul>
    <AsyncState v-if="loading" state="loading" />
    <AsyncState v-else-if="failure" :state="failure" @retry="$emit('retry')" />
    <AsyncState v-else-if="!filtered.length" state="empty" message="Keine passenden Unternehmen geladen." />
    <InfiniteSentinel v-if="more && !loading && !failure" @visible="$emit('load-more')" />
  </Card>
</template>
