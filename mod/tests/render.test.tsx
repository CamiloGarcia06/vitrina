import { expect, test } from 'claude-code/testing'

const IMAGEN = {
  id: 'a1b2c3d4e5',
  png: '/tmp/vitrina/a1b2c3d4e5.png',
  ancho: 1200,
  alto: 600,
  origen: '/tmp/captura.png',
  titulo: 'Formulario validado',
}
const ANTES = { ...IMAGEN, id: 'ffff000011', png: '/tmp/vitrina/ffff000011.png', titulo: undefined }

const fila = (output: unknown, tool = 'mcp__vitrina__mostrar_imagen') => ({
  plugin: 'vitrina',
  component: 'ToolResult',
  requestId: 'toolu_1',
  surface: 'terminal',
  props: { tool_use_id: 'toolu_1', tool, output, isErrored: false },
}) as const

test('dibuja la imagen con su título', async ($, on) => {
  on('state.get', () => ({ value: { value: { width: 10, height: 20 }, version: 1 } }))
  const ui = await $.ui.mount(fila(JSON.stringify({ ...IMAGEN, version_anterior: null })))

  expect((await ui.find({ type: 'Text', text: /Formulario validado/ }))?.text).toBe('Formulario validado')
  expect(await ui.find({ type: 'Image' })).toBeTruthy()
  expect(await ui.find({ type: 'Text', text: /Antes/ })).toBeFalsy()
  await ui.unmount()
})

test('con versión anterior dibuja antes y después', async ($, on) => {
  on('state.get', () => ({ value: { value: { width: 10, height: 20 }, version: 1 } }))
  const ui = await $.ui.mount(fila(JSON.stringify({ ...IMAGEN, anterior: ANTES.id, version_anterior: ANTES })))

  expect((await ui.find({ type: 'Text', text: /^Antes/ }))?.text).toContain('#ffff000011')
  expect((await ui.find({ type: 'Text', text: /^Ahora/ }))?.text).toContain('#a1b2c3d4e5')
  await ui.unmount()
})

test('los resultados de otras herramientas se dejan al motor', async ($, on) => {
  on('ui.render', ($, e) => {
    const { Text } = $.ui.resolve(e)

    return <Text>motor</Text>
  })
  const ui = await $.ui.mount(fila({ stdout: 'hola' }, 'Bash'))

  expect((await ui.find({ type: 'Text', text: /motor/ }))?.text).toBe('motor')
  await ui.unmount()
})

test('las capturas de pantalla se dibujan igual', async ($, on) => {
  on('state.get', () => ({ value: { value: { width: 10, height: 20 }, version: 1 } }))
  const ui = await $.ui.mount(fila(JSON.stringify({ ...IMAGEN, version_anterior: null }), 'mcp__vitrina__capturar_pantalla'))

  expect(await ui.find({ type: 'Image' })).toBeTruthy()
  await ui.unmount()
})

test('los diagramas se dibujan igual', async ($, on) => {
  on('state.get', () => ({ value: { value: { width: 10, height: 20 }, version: 1 } }))
  const ui = await $.ui.mount(fila(JSON.stringify({ ...IMAGEN, version_anterior: null }), 'mcp__vitrina__mostrar_diagrama'))

  expect(await ui.find({ type: 'Image' })).toBeTruthy()
  await ui.unmount()
})
