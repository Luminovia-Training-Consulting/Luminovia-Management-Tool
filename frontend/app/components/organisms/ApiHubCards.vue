<script setup lang="ts">
import { BookOpen, Code2, FileJson } from 'lucide-vue-next'
import { RouterLink } from 'vue-router'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
</script>

<template>
  <div class="grid gap-4 md:grid-cols-3">
    <Card accent="lilac" interactive class="grid content-between gap-4 rounded-2xl">
      <div class="space-y-3">
        <span class="grid size-11 place-items-center rounded-2xl bg-tone/15 text-tone">
          <BookOpen class="size-5" aria-hidden="true" />
        </span>
        <div class="space-y-1">
          <h3 class="font-display text-base font-semibold">API-Dokumentation</h3>
          <p class="text-sm text-muted-foreground">
            Interaktive Übersicht zum Durchsuchen und Testen freigegebener Operationen mit deinem Konto.
          </p>
        </div>
      </div>
      <Button variant="brand" shape="pill" as-child>
        <RouterLink to="/api/docs">Dokumentation öffnen</RouterLink>
      </Button>
    </Card>
    <Card accent="blue" interactive class="grid content-between gap-4 rounded-2xl">
      <div class="space-y-3">
        <span class="grid size-11 place-items-center rounded-2xl bg-tone/15 text-tone">
          <Code2 class="size-5" aria-hidden="true" />
        </span>
        <div class="space-y-1">
          <h3 class="font-display text-base font-semibold">Swagger UI</h3>
          <p class="text-sm text-muted-foreground">
            Schreibgeschützte Referenz für Parameter, Anfragekörper und Antwortformate.
          </p>
        </div>
      </div>
      <Button variant="outline" shape="pill" as-child>
        <RouterLink to="/api/swagger">Referenz öffnen</RouterLink>
      </Button>
    </Card>
    <Card accent="mint" interactive class="grid content-between gap-4 rounded-2xl">
      <div class="space-y-3">
        <span class="grid size-11 place-items-center rounded-2xl bg-tone/15 text-tone">
          <FileJson class="size-5" aria-hidden="true" />
        </span>
        <div class="space-y-1">
          <h3 class="font-display text-base font-semibold">OpenAPI JSON</h3>
          <p class="text-sm text-muted-foreground">
            Lade die vollständige OpenAPI-3.x-Spezifikation für deine Werkzeuge herunter.
          </p>
        </div>
      </div>
      <Button variant="outline" shape="pill" as-child>
        <a href="/api/openapi.json" download>Spezifikation laden</a>
      </Button>
    </Card>
  </div>
</template>
