import { expect, mock, test } from 'claude-code/testing'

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

test('una imagen recortada dice de qué tamaño era y no pasa de 24 filas', async ($, on) => {
  on('state.get', () => ({ value: { value: { width: 10, height: 20 }, version: 1 } }))
  const recortada = { ...IMAGEN, ancho: 900, alto: 340, base: 'bbbb', completa: [1920, 1150] }
  const ui = await $.ui.mount(fila(JSON.stringify({ ...recortada, version_anterior: null })))

  expect((await ui.find({ type: 'Text', text: /^Imagen/ }))?.text).toContain('900×340 de 1920×1150')
  await ui.unmount()

  const alta = await $.ui.mount(fila(JSON.stringify({ ...IMAGEN, ancho: 1920, alto: 1150, version_anterior: null })))
  expect((await alta.find({ type: 'Image' }))?.props.rows).toBe(24)
  await alta.unmount()
})

test('mostrar_imagen pasa las marcas al programa', async ($, on) => {
  const comandos: string[][] = []
  on('env.get', () => ({ value: '/home/p' }))
  on('process.run', ($, e) => {
    comandos.push([...e.argv])

    return { value: { exitCode: 0, stdout: JSON.stringify({ ...IMAGEN, version_anterior: null }), stderr: '', isStdoutTruncated: false, isStderrTruncated: false } }
  })
  const marcas = [{ x: 1, y: 2, ancho: 3, alto: 4, texto: 'Aquí' }]
  await $.tool.run({ tool: 'mcp__vitrina__mostrar_imagen', ruta: '/tmp/a.png', marcas, completa: true } as never)

  expect(comandos[0]).toEqual(['/home/p/.cargo/bin/vitrina', 'preparar', '/tmp/a.png', '--marcas', JSON.stringify(marcas), '--completa'])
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

const VIDEO = {
  ...IMAGEN,
  titulo: 'Grabación',
  origen: '/tmp/demo.mp4',
  version_anterior: null,
  video: { carpeta: '/tmp/vitrina/videos/a1b2c3d4e5', cuadros: 20, fps: 10, desde: 0, duracion: 30, total: 2 },
}

test('un video se dibuja con su portada y sus botones', async ($, on) => {
  on('state.get', () => ({ value: { value: { width: 10, height: 20 }, version: 1 } }))
  const ui = await $.ui.mount(fila(JSON.stringify(VIDEO), 'mcp__vitrina__mostrar_video'))

  expect((await ui.find({ type: 'Text', text: /^Video/ }))?.text).toBe('Video #a1b2c3d4e5 · 2 s')
  expect(await ui.find({ type: 'Image' })).toBeTruthy()
  expect(await ui.find({ type: 'Button', key: 'alternar' })).toBeTruthy()
  expect(await ui.find({ type: 'Button', key: 'abrir' })).toBeTruthy()
  await ui.unmount()
})

test('reproducir pasa los cuadros y el botón lo detiene', async ($, on) => {
  const reloj = mock.clock(on)
  const cuadros: string[] = []
  const comandos: string[][] = []
  on('state.get', () => ({ value: { value: { width: 10, height: 20 }, version: 1 } }))
  on('env.get', () => ({ value: '/home/p' }))
  on('process.run', ($, e) => {
    comandos.push([...e.argv])

    return { value: { exitCode: 0, stdout: JSON.stringify(VIDEO), stderr: '', isStdoutTruncated: false, isStderrTruncated: false } }
  })
  on('ui.blit', ($, e) => {
    if ('source' in e && 'file' in e.source) cuadros.push(e.source.file)

    return { value: {} }
  })
  const ui = await $.ui.mount(fila(JSON.stringify(VIDEO), 'mcp__vitrina__mostrar_video'))
  await ui.press({ key: 'alternar' })
  for (let i = 0; i < 25; i++) await reloj.advance(100)

  expect(comandos[0]).toEqual(['/home/p/.cargo/bin/vitrina', 'video', '/tmp/demo.mp4', '--desde=0', '--duracion=30'])
  expect(cuadros[0]).toBe('/tmp/vitrina/videos/a1b2c3d4e5/0001.png')
  // 2,5 s de un video de 2 s: pasó por el último cuadro y volvió a empezar.
  expect(cuadros).toContain('/tmp/vitrina/videos/a1b2c3d4e5/0020.png')
  expect(cuadros.filter(c => c.endsWith('/0002.png')).length).toBe(2)
  expect((await ui.find({ type: 'Button', key: 'alternar' }))?.text).toContain('Detener')

  await ui.press({ key: 'alternar' })
  expect((await ui.find({ type: 'Button', key: 'alternar' }))?.text).toContain('Reproducir')
  await ui.unmount()
})

test('el video se detiene solo', async ($, on) => {
  const reloj = mock.clock(on)
  let blits = 0
  on('state.get', () => ({ value: { value: { width: 10, height: 20 }, version: 1 } }))
  on('env.get', () => ({ value: '/home/p' }))
  on('process.run', () => ({ value: { exitCode: 0, stdout: JSON.stringify(VIDEO), stderr: '', isStdoutTruncated: false, isStderrTruncated: false } }))
  on('ui.blit', () => {
    blits++

    return { value: {} }
  })
  const ui = await $.ui.mount(fila(JSON.stringify(VIDEO), 'mcp__vitrina__mostrar_video'))
  await ui.press({ key: 'alternar' })
  for (let i = 0; i < 620; i++) await reloj.advance(100)

  expect((await ui.find({ type: 'Button', key: 'alternar' }))?.text).toContain('Reproducir')
  const alParar = blits
  await reloj.advance(5000)
  expect(blits).toBe(alParar)
  await ui.unmount()
})
