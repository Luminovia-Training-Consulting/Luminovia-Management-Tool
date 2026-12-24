<script setup lang="ts">
import { portalCardClass } from '~/lib/tones'
</script>

<template>
  <div class="grid gap-4 md:grid-cols-3">
    <UCard
      :class="portalCardClass({ accent: 'lilac', interactive: true })"
      :ui="{ body: 'grid h-full content-between gap-4' }"
    >
      <div class="space-y-3">
        <span class="grid size-11 place-items-center rounded-2xl bg-tone/15 text-tone">
          <UIcon name="i-lucide-book-open" class="size-5" aria-hidden="true" />
        </span>
        <div class="space-y-1">
          <h3 class="font-display text-base font-semibold">API-Dokumentation</h3>
          <p class="text-sm text-muted-foreground">
            Interaktive Übersicht zum Durchsuchen und Testen freigegebener Operationen mit deinem Konto.
          </p>
        </div>
      </div>
      <UButton
        to="/api/docs"
        color="primary"
        variant="solid"
        class="rounded-full bg-linear-110 from-brand to-brand-deep text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
      >
        Dokumentation öffnen
      </UButton>
    </UCard>
    <UCard
      :class="portalCardClass({ accent: 'blue', interactive: true })"
      :ui="{ body: 'grid h-full content-between gap-4' }"
    >
      <div class="space-y-3">
        <span class="grid size-11 place-items-center rounded-2xl bg-tone/15 text-tone">
          <UIcon name="i-lucide-code-2" class="size-5" aria-hidden="true" />
        </span>
        <div class="space-y-1">
          <h3 class="font-display text-base font-semibold">Swagger UI</h3>
          <p class="text-sm text-muted-foreground">
            Schreibgeschützte Referenz für Parameter, Anfragekörper und Antwortformate.
          </p>
        </div>
      </div>
      <UButton to="/api/swagger" color="neutral" variant="outline" class="rounded-full">
        Referenz öffnen
      </UButton>
    </UCard>
    <UCard
      :class="portalCardClass({ accent: 'mint', interactive: true })"
      :ui="{ body: 'grid h-full content-between gap-4' }"
    >
      <div class="space-y-3">
        <span class="grid size-11 place-items-center rounded-2xl bg-tone/15 text-tone">
          <UIcon name="i-lucide-file-json" class="size-5" aria-hidden="true" />
        </span>
        <div class="space-y-1">
          <h3 class="font-display text-base font-semibold">OpenAPI JSON</h3>
          <p class="text-sm text-muted-foreground">
            Lade die vollständige OpenAPI-3.x-Spezifikation für deine Werkzeuge herunter.
          </p>
        </div>
      </div>
      <UButton
        href="/api/openapi.json"
        download
        external
        color="neutral"
        variant="outline"
        class="rounded-full"
      >
        Spezifikation laden
      </UButton>
    </UCard>
  </div>
</template>
