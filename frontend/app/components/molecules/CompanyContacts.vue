<script setup lang="ts">
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import type { CompanyContact } from '~/lib/company-directory'

defineProps<{
  rows: CompanyContact[]
  loading: boolean
  more: boolean
  failure?: 'unavailable' | 'denied'
  canDelete?: boolean
  defaultContactId?: string | null
  defaultContactSource?: 'company_default' | 'company_single' | 'none' | null
  canSetDefault?: boolean
  defaultBusy?: boolean
}>()
defineEmits<{
  load: []
  edit: [contact: CompanyContact | null]
  remove: [contact: CompanyContact]
  'set-default': [contact: CompanyContact]
}>()
</script>

<template>
  <section class="space-y-3 border-t border-hairline pt-4" aria-label="Ansprechpersonen">
    <h3 class="font-semibold">Ansprechpersonen</h3>
    <Button size="sm" variant="outline" :disabled="loading" @click="$emit('edit', null)"
      >Kontakt anlegen</Button
    >
    <ul class="divide-y divide-hairline text-sm">
      <li v-for="row in rows" :key="row.id" class="space-y-1 py-3 wrap-anywhere">
        <p class="flex flex-wrap items-center gap-2 font-medium">
          <span>{{ row.name || 'Ohne Namen' }}</span>
          <Badge
            v-if="defaultContactId === row.id"
            :variant="defaultContactSource === 'company_single' ? 'info' : 'default'"
          >
            Standardkontakt
          </Badge>
          <Badge v-if="row.archived_at" variant="secondary">Archiviert</Badge>
        </p>
        <p v-if="row.position" class="text-muted-foreground">{{ row.position }}</p>
        <p v-if="row.email">{{ row.email }}</p>
        <p v-if="row.phone">{{ row.phone }}</p>
        <div class="flex flex-wrap items-center gap-1 pt-1">
          <Button
            v-if="
              canSetDefault &&
              !row.archived_at &&
              (defaultContactId !== row.id || defaultContactSource === 'company_single')
            "
            size="sm"
            variant="outline"
            :disabled="loading || defaultBusy"
            @click="$emit('set-default', row)"
            >Als Standardkontakt</Button
          >
          <Button size="sm" variant="ghost" :disabled="loading || defaultBusy" @click="$emit('edit', row)"
            >Kontakt bearbeiten</Button
          >
          <Button
            v-if="canDelete"
            size="sm"
            variant="ghost"
            class="text-danger"
            :disabled="loading || defaultBusy"
            @click="$emit('remove', row)"
            >Kontakt löschen</Button
          >
        </div>
      </li>
    </ul>
    <AsyncState v-if="loading" state="loading" />
    <AsyncState v-else-if="failure" :state="failure" @retry="$emit('load')" />
    <p v-else-if="!rows.length" class="text-sm text-muted-foreground">Keine Ansprechpersonen hinterlegt.</p>
    <InfiniteSentinel v-else-if="more" @visible="$emit('load')" />
  </section>
</template>
