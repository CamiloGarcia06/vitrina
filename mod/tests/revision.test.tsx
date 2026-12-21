import type { TestBody } from 'claude-code/testing'
import { expect, test } from 'claude-code/testing'

const ARCHIVO = { estado: 'cambiado', mas: 1, menos: 1, binario: false, nybo: false, suelto: false, diff: '@@ -1 +1 @@\n-hola\n+buenas\n', cortado: false }
const REVISION = {
  repo: 'saludos',
  rama: 'feature/saludo',
  base: 'main',
  spec: {
    titulo: 'Saludo formal',
    estado: 'verified',
    ciclo: '2',
    requisitos: [
      { id: 'REQ-001', titulo: 'Saluda de usted', pruebas: [{ id: 'TC-001', hecha: true, texto: 'saluda al entrar' }] },
      { id: 'REQ-002', titulo: 'Se despide', pruebas: [{ id: 'TC-002', hecha: false, texto: 'dice adiós' }] },
    ],
  },
  archivos: [
    { ...ARCHIVO, ruta: 'saludo.py' },
    { ...ARCHIVO, ruta: 'logo.png', estado: 'nuevo', binario: true, diff: '' },
    { ...ARCHIVO, ruta: '.nybo/plans/saludo/spec.md', nybo: true },
    { ...ARCHIVO, ruta: 'notas.txt', estado: 'nuevo', suelto: true },
  ],
}

const PANEL = {
  plugin: 'vitrina',
  component: 'Pane',
  requestId: 'revision',
  surface: 'terminal',
  props: { title: 'Revisión', isFocused: true, bodyColumns: 100, placement: 'dock', scroll: { offset: 0, bodyRows: 30, contentRows: 30 }, view: {} },
} as const

type Prueba = Parameters<TestBody>

// Corre /revision con lo que respondería el programa y dice qué se pidió.
async function correr($: Prueba[0], on: Prueba[1], salida: unknown, args = '') {
  const pedido = { comandos: [] as string[][], paneles: [] as unknown[] }
  on('env.get', () => ({ value: '/home/p' }))
  on('process.run', ($, e) => {
    pedido.comandos.push([...e.argv])
    const falla = typeof salida === 'string'

    return { value: { exitCode: falla ? 1 : 0, stdout: falla ? '' : JSON.stringify(salida), stderr: falla ? salida : '', isStdoutTruncated: false, isStderrTruncated: false } }
  })
  on('ui.open', ($, e) => {
    pedido.paneles.push(e)

    return { value: { isPlaced: true } } as never
  })
  const { text } = await $.command.run({ command: 'revision', args, presentation: { isFullscreen: true, columns: 200 } } as never)

  return { ...pedido, text }
}

test('la lista muestra requisitos y archivos, con nybo y lo suelto plegado', async ($, on) => {
  const { comandos, paneles } = await correr($, on, REVISION, '~/saludos')
  expect(comandos[0]).toEqual(['/home/p/.cargo/bin/vitrina', 'revision', '--', '/home/p/saludos'])
  expect(paneles[0]).toMatchObject({ id: 'revision', focus: true, closeOnEscape: true, columns: 90 })

  const ui = await $.ui.mount(PANEL)
  expect(await ui.find({ type: 'Text', text: /estado verified · ciclo 2 · 1 de 2 pruebas/ })).toBeTruthy()
  expect(await ui.find({ type: 'Text', text: /^✓ REQ-001 Saluda de usted/ })).toBeTruthy()
  expect(await ui.find({ type: 'Text', text: /^○ REQ-002/ })).toBeTruthy()
  expect(await ui.find({ type: 'Button', key: 'archivo:saludo.py' })).toBeTruthy()
  expect(await ui.find({ type: 'Button', key: 'archivo:notas.txt' })).toBeFalsy()
  expect(await ui.find({ type: 'Button', key: 'archivo:.nybo/plans/saludo/spec.md' })).toBeFalsy()

  await ui.press({ key: 'grupo:nybo' })
  expect(await ui.find({ type: 'Button', key: 'archivo:.nybo/plans/saludo/spec.md' })).toBeTruthy()
  await ui.press({ key: 'grupo:nybo' })
  expect(await ui.find({ type: 'Button', key: 'archivo:.nybo/plans/saludo/spec.md' })).toBeFalsy()
  await ui.unmount()
})

test('abre un diff, pasa al siguiente y vuelve', async ($, on) => {
  await correr($, on, REVISION)
  const ui = await $.ui.mount(PANEL)
  await ui.press({ key: 'archivo:saludo.py' })
  expect((await ui.find({ type: 'Code' }))?.props).toMatchObject({ format: 'diff', source: ARCHIVO.diff })
  expect(await ui.find({ type: 'Text', text: /1 de 2/ })).toBeTruthy()

  // Solo recorre los de su grupo, y al final da la vuelta.
  await ui.press({ key: 'siguiente' })
  expect(await ui.find({ type: 'Text', text: /Archivo binario/ })).toBeTruthy()
  await ui.press({ key: 'siguiente' })
  expect(await ui.find({ type: 'Code' })).toBeTruthy()
  await ui.press({ key: 'anterior' })
  expect(await ui.find({ type: 'Text', text: /logo\.png/ })).toBeTruthy()

  await ui.press({ key: 'volver' })
  expect(await ui.find({ type: 'Text', text: /^Requisitos$/ })).toBeTruthy()
  await ui.unmount()
})

test('sin spec muestra solo los archivos', async ($, on) => {
  await correr($, on, { ...REVISION, spec: null })
  const ui = await $.ui.mount(PANEL)
  expect(await ui.find({ type: 'Text', text: /^saludos$/ })).toBeTruthy()
  expect(await ui.find({ type: 'Text', text: /^Requisitos$/ })).toBeFalsy()
  expect(await ui.find({ type: 'Button', key: 'archivo:saludo.py' })).toBeTruthy()
  await ui.unmount()
})

test('avisa si el diff no cabe entero', async ($, on) => {
  await correr($, on, { ...REVISION, archivos: [{ ...ARCHIVO, ruta: 'largo.txt', cortado: true }] })
  const ui = await $.ui.mount(PANEL)
  await ui.press({ key: 'archivo:largo.txt' })
  expect(await ui.find({ type: 'Text', text: /muy largo/ })).toBeTruthy()
  await ui.unmount()
})

test('sin cambios lo dice y no abre el panel', async ($, on) => {
  const { text, paneles } = await correr($, on, { ...REVISION, archivos: [] })
  expect(text).toBe('Sin cambios frente a main.')
  expect(paneles).toEqual([])
})

test('un error del programa se muestra tal cual', async ($, on) => {
  const { text, paneles } = await correr($, on, 'vitrina: /tmp no está en un repositorio de git\n')
  expect(text).toBe('/tmp no está en un repositorio de git')
  expect(paneles).toEqual([])
})
