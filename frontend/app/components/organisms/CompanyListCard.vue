<script setup lang="ts">
import { Building2, ChevronRight } from 'lucide-vue-next'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import type { Company } from '~/lib/company-directory'
import { cn } from '~/lib/utils'

defineProps<{
  filtered: Company[]
  totalLoaded: number
  selectedId?: string
  loading: boolean
  failure?: 'unavailable' | 'denied'
  more: boolean
}>()

defineEmits<{
  select: [company: Company]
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
      <li v-for="company in filtered" :key="company.id">
        <Button
          variant="ghost"
          :aria-expanded="selectedId === company.id"
          :class="
            cn(
              'w-full justify-start gap-3 px-3 py-4 text-left whitespace-normal',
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
    <Button
      v-if="more && !loading && !failure"
      variant="outline"
      shape="pill"
      class="w-full"
      @click="$emit('load-more')"
      >Weitere Unternehmen laden</Button
    >
  </Card>
</template>
