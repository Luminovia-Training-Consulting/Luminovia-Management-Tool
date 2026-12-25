// @vitest-environment happy-dom
import { BlobReader, BlobWriter, TextReader, ZipWriter } from '@zip.js/zip.js'
import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { coursePackageDigest } from '../shared/courses/course-package-archive'
import { h5pRuntimeHost } from '../app/lib/h5p-playback'
import { readH5pPackage } from '../app/lib/h5p-import'
import { reviewH5pPackage } from '../app/lib/h5p-runtime-package'
import { computed, effectScope, shallowRef } from 'vue'
import H5pAttributionCard from '../app/components/organisms/H5pAttributionCard.vue'
import H5pActivityList from '../app/components/organisms/H5pActivityList.vue'
import H5pRuntimeFrame from '../app/components/organisms/H5pRuntimeFrame.vue'
import { useCourseH5pPlayback } from '../app/composables/courses/useCourseH5pPlayback'
import type { WorkspaceContext } from '../app/lib/course-workspace'

const runId = '02cf61e1-98ab-41e0-b2ab-4bd33c59bc55'
const actorId = '53efe02c-35e5-4db4-bfa7-72b168d53a52'
const pkgId = '11111111-1111-4111-8111-111111111111'

async function makeZipFile(entries: Record<string, string>, name = 'sample.h5p'): Promise<File> {
  const writer = new ZipWriter(new BlobWriter('application/zip'), { zip64: false })
  for (const [path, content] of Object.entries(entries)) {
    await writer.add(path, new TextReader(content))
  }
  const blob = await writer.close()
  return new File([blob], name, { type: 'application/zip' })
}

afterEach(() => {
  vi.restoreAllMocks()
})

describe('H5P helpers', () => {
  it('computes lowercase SHA-256 hex digest with coursePackageDigest', async () => {
    const bytes = new TextEncoder().encode('luminovia-h5p').buffer
    const digest = await coursePackageDigest(bytes)
    expect(digest).toMatch(/^[0-9a-f]{64}$/)
    expect(digest).toBe(await coursePackageDigest(bytes))
  })

  it('rejects same-site or malformed H5P runtime hosts', () => {
    expect(h5pRuntimeHost('h5p.portal.example', 'app.portal.example')).toBeNull()
    expect(h5pRuntimeHost('http://h5p.other.example', 'app.portal.example')).toBeNull()
    expect(h5pRuntimeHost('h5p.other.example', 'app.portal.example')).toBe('h5p.other.example')
  })

  it('parses a valid MultiChoice CC-BY-4.0 H5P archive and rejects missing attribution author', async () => {
    const valid = await makeZipFile({
      'h5p.json': JSON.stringify({
        title: 'Grundlagen Quiz',
        mainLibrary: 'H5P.MultiChoice',
        language: 'de',
        embedTypes: ['div'],
        license: 'CC BY',
        licenseVersion: '4.0',
        authors: [{ name: 'Dr. Anna Beispiel', role: 'Author' }],
        preloadedDependencies: [{ machineName: 'H5P.MultiChoice', majorVersion: 1, minorVersion: 16 }],
      }),
      'content/content.json': JSON.stringify({
        question: '<p>Was ist 2 + 2?</p>',
        answers: [
          { text: '4', correct: true },
          { text: '5', correct: false },
        ],
        behaviour: { type: 'single' },
      }),
    })
    const parsed = await readH5pPackage(valid)
    expect('question' in parsed).toBe(true)
    if ('question' in parsed) {
      expect(parsed.question.prompt).toBe('Was ist 2 + 2?')
      expect(parsed.question.correct).toBe(0)
      expect(parsed.attribution.license).toBe('CC-BY-4.0')
    }
    const review = await reviewH5pPackage(valid)
    expect(review.title).toBe('Grundlagen Quiz')
    expect(review.sha256).toMatch(/^[0-9a-f]{64}$/)

    const missingAuthor = await makeZipFile({
      'h5p.json': JSON.stringify({
        title: 'Ohne Autor',
        mainLibrary: 'H5P.MultiChoice',
        language: 'de',
        embedTypes: ['div'],
        license: 'CC BY',
        licenseVersion: '4.0',
        preloadedDependencies: [{ machineName: 'H5P.MultiChoice', majorVersion: 1, minorVersion: 16 }],
      }),
      'content/content.json': JSON.stringify({
        question: 'Frage?',
        answers: [
          { text: 'Ja', correct: true },
          { text: 'Nein', correct: false },
        ],
      }),
    })
    await expect(readH5pPackage(missingAuthor)).rejects.toMatchObject({ reason: 'license' })
  })
})

describe('H5P components', () => {
  it('renders CC BY 4.0 attribution and nested subcontent', async () => {
    const view = mount(H5pAttributionCard, {
      props: {
        credits: {
          title: 'Sammlung',
          language: 'de',
          library: 'H5P.QuestionSet 1.20',
          license: 'CC-BY-4.0',
          authors: [{ name: 'Autor A', role: 'Author' }],
          source_url: 'https://example.org/h5p/1',
          license_notice: 'Geändert',
          changes: [{ author: 'Autor B', date: '2026-01-01', log: 'Korrektur' }],
          subcontent: {
            title: 'Einzelfrage',
            language: 'de',
            library: 'H5P.TrueFalse 1.8',
            license: 'CC0-1.0',
            authors: [],
            source_url: null,
            license_notice: null,
            changes: [],
          },
        },
      },
    })
    await view.get('button').trigger('click')
    await flushPromises()
    expect(view.text()).toContain('Sammlung')
    expect(view.text()).toContain('Autor A')
    expect(view.text()).toContain('Originalquelle')
    expect(view.text()).toContain('CC0 1.0')
    view.unmount()
  })

  it('lists H5P activities with score badge and emits open/withdraw', async () => {
    const pkg = {
      id: pkgId,
      title: 'Interaktive Karte',
      sha256: 'a'.repeat(64),
      progress: { completed: true, score: 0.85 },
      practice: true as const,
    }
    const view = mount(H5pActivityList, {
      props: { packages: [pkg], hostAvailable: true, canPublish: true, busy: false, loadingLaunch: false },
    })
    expect(view.text()).toContain('Interaktive Karte')
    expect(view.text()).toContain('85 %')
    expect(view.text()).toContain('Übung')
    const buttons = view.findAll('button')
    await buttons[0]!.trigger('click')
    await buttons[1]!.trigger('click')
    expect(view.emitted('open')).toEqual([[pkg]])
    expect(view.emitted('withdraw')).toEqual([[pkg]])
    view.unmount()
  })

  it('performs transferable postMessage handshake and validates progress messages', async () => {
    const bytes = new ArrayBuffer(4)
    const launch = {
      id: pkgId,
      title: 'Test Aktivität',
      practice: false,
      sessionId: pkgId,
      url: `https://${pkgId}.h5p.runtime-isolated.example/h5p/?session=${pkgId}`,
      origin: `https://${pkgId}.h5p.runtime-isolated.example`,
      assets: [{ path: 'h5p.json', bytes }],
    }
    const view = mount(H5pRuntimeFrame, { props: { launch, canComplete: true } })
    const iframe = view.get('iframe').element as HTMLIFrameElement
    const postMessage = vi.fn()
    Object.defineProperty(iframe, 'contentWindow', { value: { postMessage }, configurable: true })

    window.dispatchEvent(
      new MessageEvent('message', {
        origin: 'https://evil.example',
        source: iframe.contentWindow,
        data: { session: pkgId, type: 'h5p-ready' },
      }),
    )
    expect(postMessage).not.toHaveBeenCalled()

    window.dispatchEvent(
      new MessageEvent('message', {
        origin: launch.origin,
        source: iframe.contentWindow,
        data: { session: pkgId, type: 'h5p-ready' },
      }),
    )
    expect(postMessage).toHaveBeenCalledWith(
      { type: 'h5p-open', session: pkgId, files: launch.assets },
      launch.origin,
      [bytes],
    )

    window.dispatchEvent(
      new MessageEvent('message', {
        origin: launch.origin,
        source: iframe.contentWindow,
        data: { session: pkgId, type: 'h5p-progress', completed: true, score: 0.85 },
      }),
    )
    expect(view.emitted('progress')).toEqual([[{ completed: true, score: 0.85 }]])
    expect(BlobReader).toBeDefined()
    view.unmount()
  })

  it('hides playback state when existingOnly and no packages exist', async () => {
    const abortSignal = vi.fn().mockResolvedValue({
      data: { can_publish: false, can_complete: true, packages: [] },
      error: null,
    })
    const setHeader = vi.fn(() => ({ abortSignal }))
    const rpc = vi.fn(() => ({ setHeader }))
    const ctxRef = shallowRef<WorkspaceContext>({
      client: {
        rpc,
        auth: {
          getSession: vi.fn().mockResolvedValue({
            data: { session: { user: { id: actorId }, access_token: 'tok' } },
            error: null,
          }),
        },
      } as unknown as SupabaseClient,
      session: { user: { id: actorId }, access_token: 'tok' } as Session,
      signal: new AbortController().signal,
      run: runId,
      config: { supabaseUrl: 'https://portal.example', supabasePublishableKey: 'pk' },
    })
    const scope = effectScope()
    const state = scope.run(() =>
      useCourseH5pPlayback({
        ctx: computed(() => ctxRef.value),
        runId: computed(() => runId),
        rawHost: computed(() => 'h5p.runtime-isolated.example'),
        allowAssessment: computed(() => false),
        existingOnly: computed(() => true),
      }),
    )!
    await flushPromises()
    expect(rpc).toHaveBeenCalledWith('course_h5p_packages', { p_run_id: runId })
    expect(state.visible.value).toBe(false)
    scope.stop()
  })
})
