import { readdirSync, readFileSync } from 'node:fs'
import { relative, resolve, sep } from 'node:path'
const root = resolve('app')
const layers = ['ui', 'atoms', 'molecules', 'organisms', 'templates']
const failures: string[] = []
for (const file of readdirSync(root, { recursive: true })) {
  if (!file.endsWith('.vue')) continue
  const source = readFileSync(resolve(root, file), 'utf8')
  const [folder, layer] = file.split(sep)
  const component = folder === 'components'
  const fail = (reason: string) => failures.push(relative(process.cwd(), resolve(root, file)) + ' ' + reason)
  if (/#[\da-f]{3,8}\b|\b(?:rgb|hsl|oklch)a?\(|<style\b|\s:?[sS]tyle=/.test(source))
    fail('Use the central theme')
  if (layer !== 'ui' && /<(?:button|textarea|input|select|dialog)\b/.test(source))
    fail('Use a shared primitive')
  if (!component) continue
  if (!layers.includes(layer)) fail('Unknown component layer')
  if (layer !== 'templates' && /\b(?:usePortal\w*|useFetch|useRoute|useRouter|fetch)\(/.test(source))
    fail('Move data and routing out of controlled components')
  for (const match of source.matchAll(/from ['"]~\/components\/(\w+)\//g)) {
    if (layers.indexOf(match[1]) > layers.indexOf(layer)) fail('Upward dependency on ' + match[1])
  }
}
if (failures.length) throw Error(failures.join('\n'))
console.log('Vue component boundaries, primitives and tokens checked')
