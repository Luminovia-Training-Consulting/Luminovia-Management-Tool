// @vitest-environment happy-dom
import USelect from '@nuxt/ui/components/Select.vue'
import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import ApiCatalogueBrowser from '../app/components/organisms/ApiCatalogueBrowser.vue'
import {
  OpenApiLoadError,
  allowedExplorerRequest,
  dereferenceOpenApiNode,
  executeExplorerRequest,
  listApiOperations,
  loadOpenApiDocument,
  resolveOpenApiBaseUrl,
  type OpenApiDocument,
} from '../app/lib/developer-api'
import type { CompanyContext } from '../app/lib/company-directory'

const scopedRpcMock = vi.fn()
let mockedCtx: CompanyContext | undefined
vi.mock('~/lib/scoped-rpc', () => ({
  scopedRpc: (...args: unknown[]) => scopedRpcMock(...args),
}))
vi.mock('~/components/templates/AdminAccess.vue', async () => {
  const { defineComponent } = await import('vue')
  return {
    default: defineComponent({
      name: 'AdminAccess',
      setup(_, { slots }) {
        return () => (mockedCtx ? slots.default?.({ ctx: mockedCtx }) : null)
      },
    }),
  }
})
vi.mock('~/components/templates/CompanyRoster.vue', async () => {
  const { defineComponent, h } = await import('vue')
  return {
    __esModule: true,
    __isTeleport: false,
    __isKeepAlive: false,
    default: defineComponent({
      name: 'CompanyRoster',
      props: {
        company: { type: Object, required: true },
        autoLoadBlocks: { type: Boolean, default: false },
      },
      setup(props) {
        return () =>
          h('div', {
            'data-testid': 'roster-stub',
            'data-company': (props.company as { name: string }).name,
            'data-auto': String(props.autoLoadBlocks),
          })
      },
    }),
  }
})

const sampleDoc: OpenApiDocument = {
  openapi: '3.1.0',
  info: { title: 'Test API', version: '1.2.3' },
  paths: {
    '/rpc/courses': {
      parameters: [{ name: 'tenant', in: 'header', required: false }],
      post: {
        tags: ['Kurse'],
        summary: 'Kurse anlegen',
        description: 'Erstellt einen neuen Kurs.',
        requestBody: { content: { 'application/json': { schema: { type: 'object' } } } },
        responses: { '201': { description: 'Created' } },
      },
      get: {
        tags: ['Kurse'],
        summary: 'Kurse lesen',
        parameters: [{ name: 'limit', in: 'query', required: false, description: 'Maximalanzahl' }],
        responses: { '200': { description: 'OK' } },
      },
    },
    '/health': {
      get: {
        summary: 'Status prüfen',
        responses: { '200': { description: 'Healthy' } },
      },
    },
  },
}

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  scopedRpcMock.mockReset()
  mockedCtx = undefined
})

describe('developer-api helpers', () => {
  it('lists and sorts documented HTTP operations while merging parameters', () => {
    const ops = listApiOperations(sampleDoc)
    expect(ops.map((op) => op.id)).toEqual(['get:/health', 'get:/rpc/courses', 'post:/rpc/courses'])
    expect(ops[0]?.tag).toBe('Allgemein')
    expect(ops[1]?.parameters.map((p) => `${p.in}:${p.name}`)).toEqual(['header:tenant', 'query:limit'])
    expect(ops[2]?.parameters.map((p) => `${p.in}:${p.name}`)).toEqual(['header:tenant'])
  })

  it('strictly allowlists documented paths and methods and blocks traversal', () => {
    expect(allowedExplorerRequest('/rpc/courses', 'GET', sampleDoc)).toBe(true)
    expect(allowedExplorerRequest('/rpc/courses', 'post', sampleDoc)).toBe(true)
    expect(allowedExplorerRequest('/health', 'get', sampleDoc)).toBe(true)

    expect(allowedExplorerRequest('/rpc/courses', 'delete', sampleDoc)).toBe(false)
    expect(allowedExplorerRequest('/unknown', 'get', sampleDoc)).toBe(false)
    expect(allowedExplorerRequest('/health/../rpc/courses', 'get', sampleDoc)).toBe(false)
    expect(allowedExplorerRequest('/%2e%2e/etc/passwd', 'get', sampleDoc)).toBe(false)
    expect(allowedExplorerRequest('/rpc%2fcourses', 'get', sampleDoc)).toBe(false)
    expect(allowedExplorerRequest('//evil.example/health', 'get', sampleDoc)).toBe(false)
    expect(allowedExplorerRequest('/health?x=1', 'get', sampleDoc)).toBe(false)
    expect(allowedExplorerRequest('/health#frag', 'get', sampleDoc)).toBe(false)
    expect(allowedExplorerRequest('__proto__', 'get', sampleDoc)).toBe(false)
    expect(allowedExplorerRequest('constructor', 'get', sampleDoc)).toBe(false)
  })

  it('loads and validates OpenAPI documents with strict fetch options', async () => {
    const fetchMock = vi.fn().mockResolvedValueOnce(
      new Response(JSON.stringify(sampleDoc), {
        status: 200,
        headers: { 'content-type': 'application/json' },
      }),
    )
    vi.stubGlobal('fetch', fetchMock)
    const loaded = await loadOpenApiDocument('/api/openapi.json')
    expect(loaded.openapi).toBe('3.1.0')
    expect(fetchMock).toHaveBeenCalledWith(
      '/api/openapi.json',
      expect.objectContaining({
        cache: 'no-store',
        credentials: 'omit',
        redirect: 'error',
      }),
    )

    fetchMock.mockResolvedValueOnce(new Response('not found', { status: 404 }))
    await expect(loadOpenApiDocument('/api/explorer.json')).rejects.toMatchObject({
      name: 'OpenApiLoadError',
      status: 404,
    })

    fetchMock.mockResolvedValueOnce(
      new Response(JSON.stringify({ swagger: '2.0', paths: {} }), {
        status: 200,
        headers: { 'content-type': 'application/json' },
      }),
    )
    await expect(loadOpenApiDocument('/api/openapi.json')).rejects.toBeInstanceOf(OpenApiLoadError)

    fetchMock.mockResolvedValueOnce(
      new Response('<!doctype html><div id="__nuxt"></div>', {
        status: 200,
        headers: { 'content-type': 'text/html; charset=utf-8' },
      }),
    )
    await expect(loadOpenApiDocument('/api/explorer.json')).rejects.toMatchObject({
      name: 'OpenApiLoadError',
      message: 'invalid_openapi_content_type',
      status: 200,
    })

    fetchMock.mockResolvedValueOnce(
      new Response('<!doctype html><div id="__nuxt"></div>', {
        status: 200,
        headers: { 'content-type': 'text/html; charset=utf-8' },
      }),
    )
    const htmlResult = await executeExplorerRequest({
      backendUrl: 'https://portal.example.com/backend',
      allowedOrigins: ['https://portal.example.com'],
      doc: sampleDoc,
      path: '/health',
      method: 'get',
    })
    expect(htmlResult.ok).toBe(false)
    expect(htmlResult.json).toBeUndefined()
    expect(htmlResult.error).toBe('Unerwartete HTML-Antwort.')
  })

  it('executes requests safely against allowed backend URL and redacts sensitive headers', async () => {
    const fetchMock = vi.fn().mockResolvedValueOnce(
      new Response(JSON.stringify({ items: [1, 2] }), {
        status: 200,
        statusText: 'OK',
        headers: {
          'content-type': 'application/json',
          'set-cookie': 'secret=1',
          'x-request-id': 'abc',
        },
      }),
    )
    vi.stubGlobal('fetch', fetchMock)

    const blocked = await executeExplorerRequest({
      backendUrl: 'https://portal.example.com',
      allowedOrigins: ['https://portal.example.com'],
      doc: sampleDoc,
      path: '/rpc/../secret',
      method: 'get',
    })
    expect(blocked.ok).toBe(false)
    expect(fetchMock).not.toHaveBeenCalled()

    const badOrigin = await executeExplorerRequest({
      backendUrl: 'https://evil.example.com',
      allowedOrigins: ['https://portal.example.com'],
      doc: sampleDoc,
      path: '/health',
      method: 'get',
    })
    expect(badOrigin.ok).toBe(false)
    expect(fetchMock).not.toHaveBeenCalled()

    const result = await executeExplorerRequest({
      backendUrl: 'https://portal.example.com/backend',
      allowedOrigins: ['https://portal.example.com'],
      accessToken: 'tok-123',
      doc: sampleDoc,
      path: '/rpc/courses',
      method: 'get',
      queryParams: { limit: '5', empty: '' },
    })
    expect(result.ok).toBe(true)
    expect(result.status).toBe(200)
    expect(result.json).toEqual({ items: [1, 2] })
    expect(result.headers['x-request-id']).toBe('abc')
    expect(result.headers['set-cookie']).toBeUndefined()
    expect(fetchMock).toHaveBeenCalledWith(
      'https://portal.example.com/backend/rpc/courses?limit=5',
      expect.objectContaining({
        method: 'GET',
        credentials: 'omit',
        redirect: 'error',
        headers: expect.objectContaining({
          Authorization: 'Bearer tok-123',
        }),
      }),
    )
  })
  it('dereferences local #/components/ $refs safely with cycle and prototype guards', () => {
    const refDoc: OpenApiDocument = {
      openapi: '3.1.0',
      paths: {
        '/rpc/nodes': {
          post: {
            tags: ['Graph'],
            parameters: [
              {
                name: 'filter',
                in: 'query',
                schema: { $ref: '#/components/schemas/Tag~1Name' },
              },
            ],
            requestBody: {
              content: {
                'application/json': {
                  schema: { $ref: '#/components/schemas/NodeInput' },
                },
              },
            },
            responses: {
              '200': { $ref: '#/components/responses/NodeResponse' },
              '400': {
                content: {
                  'application/json': {
                    schema: { $ref: '#/components/schemas/__proto__' },
                  },
                },
              },
            },
          },
        },
      },
      components: {
        schemas: {
          'Tag/Name': { type: 'string', description: 'Escaped pointer' },
          Label: { type: 'string' },
          NodeInput: {
            type: 'object',
            properties: {
              primary: { $ref: '#/components/schemas/Label' },
              secondary: { $ref: '#/components/schemas/Label' },
              next: { $ref: '#/components/schemas/NodeInput' },
            },
          },
        },
        responses: {
          NodeResponse: {
            description: 'OK',
            content: {
              'application/json': {
                schema: { $ref: '#/components/schemas/NodeInput' },
              },
            },
          },
        },
      },
    }

    const [op] = listApiOperations(refDoc)
    expect(op?.parameters[0]?.schema).toEqual({ type: 'string', description: 'Escaped pointer' })
    expect(op?.requestBody).toEqual({
      content: {
        'application/json': {
          schema: {
            type: 'object',
            properties: {
              primary: { type: 'string' },
              secondary: { type: 'string' },
              next: { $ref: '#/components/schemas/NodeInput' },
            },
          },
        },
      },
    })
    expect(op?.responses?.['200']).toMatchObject({ description: 'OK' })
    expect(op?.responses?.['400']).toEqual({
      content: { 'application/json': { schema: { $ref: '#/components/schemas/__proto__' } } },
    })
    expect(dereferenceOpenApiNode({ $ref: 'https://evil.example/schema.json' }, refDoc)).toEqual({
      $ref: 'https://evil.example/schema.json',
    })
  })

  it('resolves OpenAPI base URL preferring doc.servers[0].url with safe fallback', () => {
    expect(
      resolveOpenApiBaseUrl(
        { servers: [{ url: 'https://api.example.com/v1/' }] },
        'https://fallback.example.com',
        'https://portal.example.com',
      ),
    ).toBe('https://api.example.com/v1')
    expect(
      resolveOpenApiBaseUrl(
        { servers: [{ url: '/backend/' }] },
        'https://fallback.example.com',
        'https://portal.example.com',
      ),
    ).toBe('https://portal.example.com/backend')
    expect(
      resolveOpenApiBaseUrl(
        { servers: [{ url: '   ' }] },
        'https://fallback.example.com/api/',
        'https://portal.example.com',
      ),
    ).toBe('https://fallback.example.com/api')
    expect(
      resolveOpenApiBaseUrl(
        { servers: [{ url: 'javascript:alert(1)' }] },
        'https://fallback.example.com/api',
        'https://portal.example.com',
      ),
    ).toBe('https://fallback.example.com/api')
    expect(
      resolveOpenApiBaseUrl(
        { servers: [{ url: 'https://user:pass@evil.example.com' }] },
        '',
        'https://portal.example.com',
      ),
    ).toBe('https://portal.example.com')
  })
})

describe('ApiCatalogueBrowser organism', () => {
  it('filters by search and tag and hides try-it forms when read-only', async () => {
    const ops = listApiOperations(sampleDoc)
    const wrapper = mount(ApiCatalogueBrowser, {
      props: {
        operations: ops,
        interactive: false,
      },
    })
    expect(wrapper.text()).toContain('3 von 3 Operationen')
    expect(wrapper.find('form').exists()).toBe(false)

    wrapper.findAllComponents(USelect)[0]!.vm.$emit('update:modelValue', 'Kurse')
    await nextTick()
    expect(wrapper.text()).toContain('2 von 3 Operationen')

    await wrapper.get('input[type="search"]').setValue('anlegen')
    expect(wrapper.text()).toContain('1 von 3 Operationen')
    expect(wrapper.text()).toContain('Kurse anlegen')

    await wrapper.get('input[type="search"]').setValue('gibts-nicht')
    expect(wrapper.text()).toContain('Keine passenden API-Operationen gefunden.')
    wrapper.unmount()
  })

  it('prefers servers[0].url over baseUrl when building endpoint snippets', async () => {
    const ops = listApiOperations(sampleDoc)
    const getHealth = ops.find((op) => op.id === 'get:/health')!
    const wrapper = mount(ApiCatalogueBrowser, {
      props: {
        operations: [getHealth],
        baseUrl: 'https://fallback.example.com',
        servers: [{ url: 'https://docs-server.example.com/api/' }],
      },
    })
    const row = wrapper.findComponent({ name: 'ApiOperationRow' })
    expect(row.props('endpointUrl')).toBe('https://docs-server.example.com/api/health')
    expect(row.props('curlSnippet')).toContain('https://docs-server.example.com/api/health')
    expect(row.props('fetchSnippet')).toContain('https://docs-server.example.com/api/health')
    expect(row.props('endpointUrl')).not.toContain('https://fallback.example.com')
    wrapper.unmount()
  })

  it('emits execute with operation, query and body in interactive mode and displays result', async () => {
    const ops = listApiOperations(sampleDoc)
    const postCourse = ops.find((op) => op.id === 'post:/rpc/courses')!
    const wrapper = mount(ApiCatalogueBrowser, {
      props: {
        operations: [postCourse],
        interactive: true,
        busy: {},
        result: {
          [postCourse.id]: {
            ok: true,
            status: 201,
            statusText: 'Created',
            headers: {},
            text: '{"id":"c1"}',
            json: { id: 'c1' },
          },
        },
      },
    })

    // Expand disclosure to render try-it form content.
    await wrapper.get('button[aria-expanded]:not([role="combobox"])').trigger('click')
    expect(wrapper.find('form').exists()).toBe(true)
    expect(wrapper.text()).toContain('HTTP 201 Created')
    expect(wrapper.text()).toContain('"c1"')

    await wrapper.get('form input').setValue('dryRun=true')
    await wrapper.get('form textarea').setValue('{"title":"Vue"}')
    await wrapper.get('form').trigger('submit')

    expect(wrapper.emitted('execute')).toEqual([
      [
        {
          operation: postCourse,
          query: { dryRun: 'true' },
          body: '{"title":"Vue"}',
        },
      ],
    ])
    wrapper.unmount()
  })

  it('generates request body samples for OpenAPI 3.1 nullable unions and dereferenced schemas', async () => {
    const unionDoc: OpenApiDocument = {
      openapi: '3.1.0',
      paths: {
        '/rpc/sample': {
          post: {
            tags: ['Demo'],
            requestBody: {
              content: {
                'application/json': {
                  schema: { $ref: '#/components/schemas/Payload' },
                },
              },
            },
          },
        },
      },
      components: {
        schemas: {
          Payload: {
            type: 'object',
            properties: {
              note: { oneOf: [{ type: 'string' }, { type: 'null' }] },
              count: { anyOf: [{ type: 'integer' }, { type: 'null' }] },
              active: { type: ['boolean', 'null'] },
              nested: {
                oneOf: [
                  { type: 'null' },
                  {
                    type: 'object',
                    properties: {
                      label: { anyOf: [{ type: 'string' }, { type: 'null' }] },
                    },
                  },
                ],
              },
              version: { const: 'v1' },
              emptyOnly: { oneOf: [{ type: 'null' }] },
            },
          },
        },
      },
    }
    const [op] = listApiOperations(unionDoc)
    const wrapper = mount(ApiCatalogueBrowser, {
      props: { operations: [op!], interactive: true },
    })
    await wrapper.get('button[aria-expanded]:not([role="combobox"])').trigger('click')
    const sampleButton = wrapper.findAll('button').find((btn) => btn.text().includes('Beispiel generieren'))!
    await sampleButton.trigger('click')
    const value = (wrapper.get('form textarea').element as HTMLTextAreaElement).value
    expect(JSON.parse(value)).toEqual({
      note: '',
      count: 0,
      active: false,
      nested: { label: '' },
      version: 'v1',
      emptyOnly: null,
    })
    wrapper.unmount()
  })
})

describe('AdminLecturerBlocks template', () => {
  it('renders PageHeader, loads active companies, mounts CompanyRoster with autoLoadBlocks and aborts on unmount', async () => {
    const { default: AdminLecturerBlocks } =
      await import('../app/components/templates/AdminLecturerBlocks.vue')
    const outerCtrl = new AbortController()
    const ctx: CompanyContext = {
      client: {} as SupabaseClient,
      session: { user: { id: 'u1' }, access_token: 'tok' } as Session,
      permissions: ['organisations.manage'],
      signal: outerCtrl.signal,
    }
    let capturedSignal: AbortSignal | undefined
    scopedRpcMock.mockImplementationOnce(async (activeCtx: CompanyContext) => {
      capturedSignal = activeCtx.signal
      return [
        {
          id: 'c1000000-0000-4000-8000-000000000001',
          name: 'Alpha GmbH',
        },
      ]
    })

    mockedCtx = ctx

    const wrapper = mount(AdminLecturerBlocks)

    await flushPromises()
    expect(wrapper.text()).toContain('Dozentensperren')
    expect(scopedRpcMock).toHaveBeenCalledWith(
      expect.anything(),
      'organisation_directory',
      expect.objectContaining({ p_lookup: 'companies', active: true }),
    )
    await vi.dynamicImportSettled()
    await flushPromises()
    const roster = wrapper.get('[data-testid="roster-stub"]')
    expect(roster.attributes('data-company')).toBe('Alpha GmbH')
    expect(roster.attributes('data-auto')).toBe('true')
    expect(capturedSignal?.aborted).toBe(false)

    wrapper.unmount()
    expect(capturedSignal?.aborted).toBe(true)
  })
})
