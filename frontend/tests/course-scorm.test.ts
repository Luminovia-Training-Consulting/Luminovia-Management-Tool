// @vitest-environment happy-dom
import { BlobWriter, TextReader, ZipWriter } from '@zip.js/zip.js'
import { flushPromises, mount } from '@vue/test-utils'
import { describe, expect, it, vi } from 'vitest'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { scormRuntimeAddress } from '../app/lib/scorm-runtime-address'
import {
  scorm2004InitialCmi,
  scorm2004ToCommitPayload,
  scormCommitPayloadSchema,
  scormPackageSchema,
  scormTotalTime,
} from '../app/lib/scorm-course'
import type { Scorm2004ApiBridge } from '../app/lib/lms-advanced'
import { scormStaticDocument, loadScormStaticPackage } from '../app/lib/scorm-static-package'
import { computed, effectScope, shallowRef } from 'vue'
import ScormPackageReviewForm from '../app/components/organisms/ScormPackageReviewForm.vue'
import ScormStaticPlayer from '../app/components/organisms/ScormStaticPlayer.vue'
import ScormActiveFrame from '../app/components/organisms/ScormActiveFrame.vue'
import { useCourseScormMaterials } from '../app/composables/courses/useCourseScormMaterials'
import type { WorkspaceContext } from '../app/lib/course-workspace'

const runId = '02cf61e1-98ab-41e0-b2ab-4bd33c59bc55'
const actorId = '53efe02c-35e5-4db4-bfa7-72b168d53a52'
const pkgId = '22222222-2222-4222-8222-222222222222'
const launchId = '33333333-3333-4333-8333-333333333333'

async function makeScormZip(indexHtml: string): Promise<ArrayBuffer> {
  const manifest = `<?xml version="1.0" encoding="utf-8"?>
<manifest identifier="m1" xmlns="http://www.imsproject.org/xsd/imscp_rootv1p1p2" xmlns:adlcp="http://www.adlnet.org/xsd/adlcp_rootv1p2">
  <metadata><schemaversion>1.2</schemaversion></metadata>
  <organizations default="org1">
    <organization identifier="org1">
      <title>SCORM Kurs</title>
      <item identifier="item1" identifierref="res1"><title>Lektion 1</title></item>
    </organization>
  </organizations>
  <resources>
    <resource identifier="res1" type="webcontent" adlcp:scormtype="sco" href="index.html">
      <file href="index.html"/>
    </resource>
  </resources>
</manifest>`
  const writer = new ZipWriter(new BlobWriter('application/zip'), { zip64: false })
  await writer.add('imsmanifest.xml', new TextReader(manifest))
  await writer.add('index.html', new TextReader(indexHtml))
  const blob = await writer.close()
  return blob.arrayBuffer()
}

describe('SCORM helpers', () => {
  it('resolves isolated runtime addresses and blocks same-site/prod loopback', () => {
    expect(
      scormRuntimeAddress(launchId, new URL('https://app.portal.example/courses'), {
        domain: 'scorm.other.example',
      })?.href,
    ).toBe(`https://${launchId.replaceAll('-', '')}.scorm.other.example/launch#${launchId}`)

    expect(
      scormRuntimeAddress(launchId, new URL('https://app.portal.example/courses'), {
        domain: 'scorm.portal.example',
      }),
    ).toBeNull()

    expect(
      scormRuntimeAddress(launchId, new URL('http://127.0.0.1:3000/'), {
        testOrigin: 'http://127.0.0.1:5761',
        isDev: false,
      }),
    ).toBeNull()

    expect(
      scormRuntimeAddress(launchId, new URL('http://127.0.0.1:3000/'), {
        testOrigin: 'http://127.0.0.1:5761',
        isDev: true,
      })?.href,
    ).toBe(`http://127.0.0.1:5761/launch#${launchId}`)
  })

  it('formats SCORM total time and enforces exact 8 CMI keys', () => {
    expect(scormTotalTime(366125)).toBe('0001:01:01.25')
    const valid = {
      'cmi.core.lesson_status': 'completed',
      'cmi.core.lesson_location': 'page-2',
      'cmi.suspend_data': 'state',
      'cmi.core.score.raw': '90',
      'cmi.core.score.min': '0',
      'cmi.core.score.max': '100',
      'cmi.core.exit': 'suspend',
      'cmi.core.session_time': '00:05:00.00',
    }
    expect(scormCommitPayloadSchema.safeParse(valid).success).toBe(true)
    expect(scormCommitPayloadSchema.safeParse({ ...valid, extra: 'nope' }).success).toBe(false)
  })

  it('sanitizes static SCORM HTML and rejects scripts or event handlers', async () => {
    const clean = scormStaticDocument(
      '<html lang="de"><head><title>T</title></head><body><h1>Hallo</h1><p>Welt</p></body></html>',
    )
    expect(clean).toContain('<h1>Hallo</h1>')
    expect(clean).toContain("script-src 'none'")
    expect(() => scormStaticDocument('<p>Hi</p><script>alert(1)</script>')).toThrow('unsupported_playback')
    expect(() => scormStaticDocument('<p onclick="alert(1)">Hi</p>')).toThrow('unsupported_playback')

    const NativeDOMParser = globalThis.DOMParser
    const adl12 = 'http://www.adlnet.org/xsd/adlcp_rootv1p2'
    vi.stubGlobal(
      'DOMParser',
      class extends NativeDOMParser {
        override parseFromString(source: string, type: DOMParserSupportedType): Document {
          const doc = super.parseFromString(source, type)
          if (type === 'application/xml') {
            for (const el of Array.from(doc.querySelectorAll('resource'))) {
              const orig = el.getAttributeNS.bind(el)
              el.getAttributeNS = (ns: string | null, local: string) => {
                if (ns === adl12 && local === 'scormtype') {
                  return el.getAttribute('adlcp:scormtype') ?? orig(ns, local)
                }
                return orig(ns, local)
              }
            }
          }
          return doc
        }
      },
    )
    try {
      const zipBytes = await makeScormZip('<article><h2>Intro</h2><p>Text</p></article>')
      const loaded = await loadScormStaticPackage(zipBytes)
      expect(loaded.report.organisation).toBe('SCORM Kurs')
      expect(loaded.pages.get('index.html')).toContain('<h2>Intro</h2>')
    } finally {
      vi.unstubAllGlobals()
    }
  })
})

describe('SCORM components', () => {
  it('renders review form report and emits publish', async () => {
    const view = mount(ScormPackageReviewForm, {
      props: {
        hasFile: true,
        reviewBusy: false,
        reviewError: '',
        report: {
          sha256: 'b'.repeat(64),
          files: 2,
          expandedBytes: 1024,
          organisation: 'Demo SCORM',
          launches: [{ id: 'sco-1', title: 'Start', path: 'index.html' }],
        },
        runtimeAvailable: true,
        useRuntime: false,
        publishBusy: false,
        publishError: '',
        publishNotice: '',
        online: true,
      },
    })
    await view.get('button').trigger('click')
    await flushPromises()
    expect(view.text()).toContain('Demo SCORM')
    expect(view.text()).toContain('index.html')
    const publishBtn = view.findAll('button').find((b) => b.text().includes('Paket veröffentlichen'))
    expect(publishBtn).toBeDefined()
    await publishBtn!.trigger('click')
    expect(view.emitted('publish')).toHaveLength(1)
    view.unmount()
  })

  it('renders static player with strict empty sandbox and emits complete', async () => {
    const view = mount(ScormStaticPlayer, {
      props: {
        summary: {
          id: pkgId,
          title: 'SCORM Kurs',
          sha256: 'a'.repeat(64),
          lessons: [{ id: 'item1', title: 'Lektion 1' }],
          completed: [],
        },
        archive: {
          launches: [{ id: 'item1', title: 'Lektion 1', path: 'index.html' }],
          pages: new Map([['index.html', '<!doctype html><html><body><p>Hallo</p></body></html>']]),
        },
        lessonId: 'item1',
        loading: false,
        error: false,
        canComplete: true,
        completeBusy: false,
        completeError: '',
      },
    })
    expect(view.get('iframe').attributes('sandbox')).toBe('')
    expect(view.get('iframe').attributes('referrerpolicy')).toBe('no-referrer')
    const completeBtn = view
      .findAll('button')
      .find((b) => b.text().includes('Lektion als abgeschlossen markieren'))
    expect(completeBtn).toBeDefined()
    await completeBtn!.trigger('click')
    expect(view.emitted('complete')).toEqual([['item1']])
    view.unmount()
  })

  it('handles runtime ready/launch handshake and validated CMI commits', async () => {
    const runtimeUrl = new URL(
      `https://${launchId.replaceAll('-', '')}.scorm.isolated.example/launch#${launchId}`,
    )
    const view = mount(ScormActiveFrame, {
      props: {
        summary: {
          id: pkgId,
          title: 'SCORM Kurs',
          sha256: 'a'.repeat(64),
          lessons: [{ id: 'item1', title: 'Lektion 1' }],
          completed: [],
          playback: 'runtime',
        },
        archive: {
          launches: [{ id: 'item1', title: 'Lektion 1', path: 'index.html' }],
          files: new Map([['index.html', new Blob(['<p>SCO</p>'])]]),
        },
        archiveError: false,
        lessonId: 'item1',
        launchId,
        runtimeUrl,
        runtimeState: {
          revision: 1,
          cmi: { 'cmi.core.lesson_status': 'incomplete' },
          total_elapsed_cs: 1200,
          student_id: 'stu-1',
          can_write: true,
        },
        runtimeError: false,
        saving: false,
        saved: false,
      },
    })
    const iframe = view.get('iframe').element as HTMLIFrameElement
    const postMessage = vi.fn()
    Object.defineProperty(iframe, 'contentWindow', { value: { postMessage }, configurable: true })

    window.dispatchEvent(
      new MessageEvent('message', {
        origin: runtimeUrl.origin,
        source: iframe.contentWindow,
        data: { launch: launchId, type: 'scorm:ready', assetFormat: 'blob' },
      }),
    )
    await flushPromises()
    expect(postMessage).toHaveBeenCalledWith(
      expect.objectContaining({
        type: 'scorm:launch',
        launch: launchId,
        path: 'index.html',
      }),
      runtimeUrl.origin,
      [],
    )

    const cmi = {
      'cmi.core.lesson_status': 'passed',
      'cmi.core.lesson_location': 'done',
      'cmi.suspend_data': '',
      'cmi.core.score.raw': '100',
      'cmi.core.score.min': '0',
      'cmi.core.score.max': '100',
      'cmi.core.exit': '',
      'cmi.core.session_time': '00:01:00.00',
    }
    window.dispatchEvent(
      new MessageEvent('message', {
        origin: runtimeUrl.origin,
        source: iframe.contentWindow,
        data: { launch: launchId, type: 'scorm:commit', cmi },
      }),
    )
    expect(view.emitted('commit')).toEqual([[cmi]])
    view.unmount()
  })

  it('hides SCORM materials state when existingOnly and catalogue is empty', async () => {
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
      useCourseScormMaterials({
        ctx: computed(() => ctxRef.value),
        runId: computed(() => runId),
        runtimeConfig: computed(() => ({ domain: 'scorm.isolated.example', isDev: false })),
        editable: computed(() => false),
        allowRuntime: computed(() => false),
        existingOnly: computed(() => true),
      }),
    )!
    await flushPromises()
    expect(rpc).toHaveBeenCalledWith('course_scorm_packages', { p_run_id: runId })
    expect(state.visible.value).toBe(false)
    scope.stop()
  })

  it('supports SCORM 2004 metadata, CMI round-trip conversion, and reactive API_1484_11 commits', async () => {
    const parsedPkg = scormPackageSchema.safeParse({
      id: pkgId,
      title: 'SCORM 2004 Kurs',
      sha256: 'c'.repeat(64),
      lessons: [{ id: 'au-1', title: 'AU 1' }],
      completed: [],
      playback: 'runtime',
      scorm_version: '2004',
      cmi5: { registration: 'reg-1', activityId: 'https://example.org/au-1', moveOn: 'passed' },
    })
    expect(parsedPkg.success).toBe(true)

    const initial = scorm2004InitialCmi({
      revision: 2,
      cmi: {
        'cmi.core.lesson_status': 'incomplete',
        'cmi.core.lesson_location': 'slide-4',
        'cmi.suspend_data': 'saved-state',
        'cmi.core.score.raw': '75',
      },
      total_elapsed_cs: 9000,
      student_id: 'stu-2',
      can_write: true,
    })
    expect(initial.completion_status).toBe('incomplete')
    expect(initial.location).toBe('slide-4')
    expect(initial.score_raw).toBe(75)
    expect(initial.total_time).toBe('PT1M30S')

    const projected = scorm2004ToCommitPayload({
      completion_status: 'completed',
      success_status: 'passed',
      score_scaled: 0.85,
      location: 'slide-9',
      suspend_data: 'done',
      exit: 'normal',
      session_time: 'PT2M5.5S',
    })
    expect(projected).toEqual({
      'cmi.core.lesson_status': 'passed',
      'cmi.core.lesson_location': 'slide-9',
      'cmi.suspend_data': 'done',
      'cmi.core.score.raw': '85',
      'cmi.core.score.min': '',
      'cmi.core.score.max': '',
      'cmi.core.exit': '',
      'cmi.core.session_time': '0000:02:05.50',
    })

    const runtimeUrl = new URL(
      `https://${launchId.replaceAll('-', '')}.scorm.isolated.example/launch#${launchId}`,
    )
    const win = window as Window & { API_1484_11?: Scorm2004ApiBridge }
    delete win.API_1484_11

    const view = mount(ScormActiveFrame, {
      props: {
        summary: {
          id: pkgId,
          title: 'SCORM 2004 Kurs',
          sha256: 'c'.repeat(64),
          lessons: [{ id: 'au-1', title: 'AU 1' }],
          completed: [],
          playback: 'runtime',
          scorm_version: '2004',
          cmi5: { moveOn: 'passed' },
        },
        archive: null,
        archiveError: false,
        lessonId: 'au-1',
        launchId,
        runtimeUrl,
        runtimeState: null,
        runtimeError: false,
        saving: false,
        saved: false,
        scormVersion: '2004',
        cmi5: { moveOn: 'passed' },
      },
    })
    await flushPromises()
    expect(view.text()).toContain('SCORM 2004 (API_1484_11)')
    expect(win.API_1484_11).toBeDefined()

    await view.setProps({
      runtimeState: {
        revision: 3,
        cmi: { 'cmi.core.lesson_location': 'bookmark-7', 'cmi.suspend_data': 'abc' },
        total_elapsed_cs: 6000,
        student_id: 'stu-2',
        can_write: true,
      },
    })
    await flushPromises()
    const bridge = win.API_1484_11!
    expect(bridge.Initialize('')).toBe('true')
    expect(bridge.GetValue('cmi.location')).toBe('bookmark-7')
    expect(bridge.GetValue('cmi.suspend_data')).toBe('abc')
    expect(bridge.SetValue('cmi.completion_status', 'completed')).toBe('true')
    expect(bridge.SetValue('cmi.success_status', 'passed')).toBe('true')
    expect(bridge.SetValue('cmi.score.scaled', '0.92')).toBe('true')
    expect(bridge.Commit('')).toBe('true')

    const emitted = view.emitted('commit2004')
    expect(emitted).toHaveLength(1)
    expect((emitted![0]![0] as { completion_status: string; success_status: string }).completion_status).toBe(
      'completed',
    )
    expect((emitted![0]![0] as { success_status: string }).success_status).toBe('passed')

    view.unmount()
    expect(win.API_1484_11).toBeUndefined()
  })
})
