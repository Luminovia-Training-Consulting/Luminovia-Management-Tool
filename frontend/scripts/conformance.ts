import { parse, compileTemplate } from 'vue/compiler-sfc'
import { readdirSync, readFileSync, statSync } from 'node:fs'
import { relative, resolve, sep } from 'node:path'
const root = resolve('app')
const layers = ['atoms', 'molecules', 'organisms', 'templates']
const directTableQuery =
  /(?<!\b(?:Array|Buffer|Uint8Array|Uint16Array|Uint32Array|Int8Array|Int16Array|Int32Array|Float32Array|Float64Array|Uint8ClampedArray))\.from\s*\(/
const legacySrcImport = /['"](?:\.\.\/)+src\//
const bannedUiImport =
  /from\s+['"](?:reka-ui|lucide-vue-next|(?:~\/|\.\.\/|\.\/)+components\/ui\/|~\/composables\/useToast|\.\.\/composables\/useToast)['"]/
const failures: string[] = []
for (const file of readdirSync(root, { recursive: true })) {
  const fullPath = resolve(root, file)
  if (!statSync(fullPath).isFile()) continue
  if (!/\.(?:[cm]?[jt]s|[jt]sx|vue)$/.test(file)) continue
  const source = readFileSync(fullPath, 'utf8')
  const fail = (reason: string) => failures.push(relative(process.cwd(), fullPath) + ' ' + reason)
  if (directTableQuery.test(source)) fail('Do not call .from() directly in frontend/app')
  if (legacySrcImport.test(source)) fail('Do not import from legacy src/')
  if (bannedUiImport.test(source)) fail('Use @nuxt/ui v4, Iconify (i-lucide-*), and #imports useToast')
  const [folder, layer] = file.split(sep)
  const component = folder === 'components'
  if (!file.endsWith('.vue')) continue
  // Type checking alone can miss invalid interpolation and event expressions.
  const { descriptor, errors } = parse(source, { filename: file })
  for (const error of errors) fail(error.message)
  if (descriptor.template && !errors.length) {
    const result = compileTemplate({
      source: descriptor.template.content,
      filename: file,
      id: file,
      isProd: true,
      compilerOptions: { expressionPlugins: ['typescript'] },
    })
    for (const error of result.errors) fail(typeof error === 'string' ? error : error.message)
  }
  if (/#[\da-f]{3,8}\b|\b(?:rgb|hsl|oklch)a?\(|<style\b|\s:?[sS]tyle=/.test(source))
    fail('Use the central theme')
  if (
    /<(?:button|textarea|input|select|dialog|table|hr|details|progress|thead|tbody|tr|th|td)\b/.test(source)
  )
    fail('Use a @nuxt/ui or shared primitive')
  if (folder === 'pages' && source.replace(/\n$/, '').split('\n').length > 25)
    fail('Keep Nuxt pages thin (<= 25 lines)')
  if (!component) continue
  if (!layers.includes(layer)) fail('Unknown component layer')
  if (layer !== 'templates' && /\b(?:usePortal\w*|useFetch|useRoute|useRouter|fetch)\(/.test(source))
    fail('Move data and routing out of controlled components')
  for (const match of source.matchAll(/from ['"]~\/components\/(\w+)\//g)) {
    if (layers.indexOf(match[1]) > layers.indexOf(layer)) fail('Upward dependency on ' + match[1])
  }
}
if (failures.length) throw Error(failures.join('\n'))
console.log('Vue component boundaries, primitives, thin pages and tokens checked')
