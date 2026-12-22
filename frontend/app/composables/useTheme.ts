import { onMounted, onUnmounted, watch } from 'vue'
import { useState } from '#imports'
type Choice = 'light' | 'dark' | 'system'
export function useThemePreference() {
  return useState<Choice>('theme', () => 'system')
}
export function useTheme() {
  const key = 'luminovia.theme'
  const preference = useThemePreference()
  let media: MediaQueryList | undefined
  function apply() {
    const root = document.documentElement
    root.classList.toggle(
      'dark',
      preference.value === 'dark' || (preference.value === 'system' && !!media?.matches),
    )
    // Keep the PWA status bar on the chosen canvas even when it differs from the OS scheme.
    // Branded overrides (meta without media) are left untouched.
    const canvas = getComputedStyle(root).getPropertyValue('--canvas').trim()
    if (canvas)
      for (const meta of document.querySelectorAll<HTMLMetaElement>('meta[name="theme-color"][media]'))
        meta.content = canvas
  }
  onMounted(() => {
    media = matchMedia('(prefers-color-scheme: dark)')
    try {
      const saved = localStorage.getItem(key)
      if (saved === 'light' || saved === 'dark') preference.value = saved
    } catch {
      /* Storage can be disabled. Keep in-memory preference. */
    }
    apply()
    media.addEventListener('change', apply)
  })
  watch(preference, (value) => {
    apply()
    try {
      localStorage.setItem(key, value)
    } catch {
      /* Storage can be disabled. Keep in-memory preference. */
    }
  })
  onUnmounted(() => media?.removeEventListener('change', apply))
  return preference
}
