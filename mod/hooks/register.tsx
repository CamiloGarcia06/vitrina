// vitrina: Claude muestra imágenes en el chat.
//
// El mod solo dibuja. Preparar la imagen (leerla, reducirla, guardarla en el
// historial, enlazar la versión anterior) lo hace el binario `vitrina`, en
// Rust; aquí se le llama y se dibuja el PNG que deja con el elemento Image,
// que el terminal pinta con el protocolo gráfico de kitty. La imagen nunca
// llega al modelo: no gasta tokens.

import type { EngineInterface, Register, Timer } from 'claude-code'
import { COMANDO_REVISION, registrarRevision } from './revision'

const MOSTRAR = 'mostrar_imagen'
const CAPTURAR = 'capturar_pantalla'
const DIAGRAMA = 'mostrar_diagrama'
const VIDEO = 'mostrar_video'
const ES_NUESTRA = /__(mostrar_imagen|capturar_pantalla|mostrar_diagrama|mostrar_video)$/

// Lo que imprime `vitrina preparar` (ver src/historial.rs, `Entrada`).
type Entrada = {
  id: string
  png: string
  ancho: number
  alto: number
  origen: string
  titulo?: string
  anterior?: string
  // Las medidas antes de recortarla alrededor de lo señalado.
  completa?: [number, number]
  base?: string
}
// Lo que añade `vitrina video` (ver src/video.rs): los cuadros, 0001.png en adelante.
type Video = { carpeta: string; cuadros: number; fps: number; desde: number; duracion: number; total: number | null }
type Ficha = Entrada & { version_anterior: Entrada | null; video?: Video }

// Si el terminal no dice su tamaño de celda, una celda típica de kitty.
const CELDA_POR_DEFECTO = { width: 10, height: 21 }
const COLUMNAS_MAX = 110
const FILAS_MAX = 32
// Una imagen o una captura, más baja: que quepan varias sin desplazarse.
const FILAS_IMAGEN = 24
// Desde esta proporción, una imagen es una franja: lado a lado no se leería.
const FRANJA = 2
// Un video se repite hasta este tiempo y se detiene solo, al final de una vuelta.
const REPETIR_MS = 60_000
// Lo que se espera a que su fila aparezca en pantalla antes de desistir.
const ESPERA_FILA_MS = 20_000

const PISTA =
  'vitrina: este terminal muestra imágenes dentro del chat. Para enseñar una página web (localhost, *.torre, un HTML) usa capturar_pantalla: ' +
  'captura con un Chromium sin ventana y la muestra en un paso, sin abrir ni tocar el navegador de la persona; no uses el navegador para esto. ' +
  'Para una imagen que ya existe en disco usa mostrar_imagen. ' +
  'Para un video o un GIF animado (una grabación de la interfaz, una animación) usa mostrar_video: se reproduce en el chat. ' +
  'Para grabar un video que muestre cómo funciona un ticket o una funcionalidad web, usa la skill video-demo. ' +
  'Para enseñar capturas de un cambio o la evidencia de un ticket, build o verificación, usa la skill evidencia-visual. ' +
  'Para explicar un flujo, una arquitectura o una secuencia con un diagrama usa mostrar_diagrama (Mermaid): un bloque ```mermaid escrito en la respuesta no se dibuja en la terminal. ' +
  'Odoo local (todos los proyectos usan localhost:8069): capturar_pantalla entra sola con admin/admin, detecta la base del proyecto que esté arriba y renueva la sesión si caduca o cambias de proyecto. ' +
  'Para llegar a algo que aparece tras una acción (un aviso, un diálogo) usa `pasos` en capturar_pantalla (clic_texto, escribir, esperar...). ' +
  'Solo si las credenciales no son admin/admin llama antes a iniciar_sesion_odoo. No escribas scripts de Playwright ni uses el navegador para esto. ' +
  'Después de un trabajo visual, o al validar una interfaz, muéstralo antes de decir que terminaste, en lugar de pedirle a la persona que abra el archivo o localhost. ' +
  'Para un arreglo visual muestra el antes y el después: captura la misma URL (o muestra la misma ruta) antes y después del cambio, y se enlazan solas. ' +
  'Señala siempre el cambio, con una etiqueta de pocas palabras: en capturar_pantalla con el paso {"resaltar": {"en": css, "color": ..., "texto": ...}}; en mostrar_imagen con `marcas`. ' +
  'Rojo para el error, verde para el resultado, azul para solo señalar. La imagen se recorta sola a esa zona; `completa` la deja entera. ' +
  'Si lo que cambió es que algo ya no está, señala la barra o la fila donde estaba («ya no aparece»), no el elemento vecino. ' +
  'Tú no recibes la imagen: la persona sí la ve.'

// El resultado de una herramienta de plugin tiene que ser texto: la ficha viaja
// como JSON y se lee de vuelta al dibujar. Lo que no sea una ficha, no se toca.
function fichaDe(salida: unknown): Ficha | null {
  if (typeof salida !== 'string') return null
  try {
    const x = JSON.parse(salida) as Ficha
    return typeof x?.png === 'string' && typeof x.ancho === 'number' ? x : null
  } catch {
    return null
  }
}

const nombreDe = (ruta: string) => ruta.split('/').pop() ?? ruta

// Columnas y filas para una imagen de ancho×alto píxeles en `columnas` de sitio,
// sin ampliarla por encima de su tamaño real.
function cajaPara(e: Entrada, columnas: number, celda: { width: number; height: number }, filasMax = FILAS_MAX) {
  let cols = Math.max(1, Math.min(columnas, Math.ceil(e.ancho / celda.width)))
  let filas = Math.round((cols * celda.width * e.alto) / (e.ancho * celda.height))
  if (filas > filasMax) {
    filas = filasMax
    cols = Math.max(1, Math.round((filas * celda.height * e.ancho) / (e.alto * celda.width)))
  }
  return { columns: Math.min(cols, 255), rows: Math.max(1, Math.min(filas, 255)) }
}

async function ejecutar($: EngineInterface, argumentos: string[]) {
  const home = (await $.env.get('HOME')) ?? ''

  return $.process.run([`${home}/.cargo/bin/vitrina`, ...argumentos], { timeoutMs: 90_000 })
}

const segundos = (n: number) => `${(Math.round(n * 10) / 10).toLocaleString('es')} s`
const rutaCuadro = (v: Video, i: number) => `${v.carpeta}/${String(i + 1).padStart(4, '0')}.png`

// «3,2 s» o, si es solo un tramo, «del segundo 5 al 35 de 80 s».
function tramoDe(v: Video) {
  const dura = v.cuadros / v.fps
  const entero = v.desde === 0 && (v.total === null || v.total - dura < 1)

  return entero ? segundos(dura) : `del segundo ${v.desde} al ${Math.round(v.desde + dura)}${v.total === null ? '' : ` de ${segundos(v.total)}`}`
}

// El video que se está reproduciendo: uno a la vez. No va en $.state porque
// depende de un temporizador, que también se pierde al recargar el mod.
type Reproduccion = { fila: string; ficha: Ficha & { video: Video }; inicio: number; cuadro: number; seVio: boolean; ocupado: boolean; timer: Timer }
let actual: Reproduccion | null = null

function detener($: EngineInterface) {
  actual?.timer.cancel()
  actual = null
  $.ui.invalidate('ui.render')
}

async function reproducir($: EngineInterface, fila: string, ficha: Ficha & { video: Video }) {
  const ahora = await $.clock.now()
  actual?.timer.cancel()
  const { video } = ficha
  const vuelta = (video.cuadros / video.fps) * 1000
  const limite = Math.ceil(REPETIR_MS / vuelta) * vuelta

  const avanzar = async () => {
    if (actual !== esta || esta.ocupado) return
    esta.ocupado = true
    const pasado = (await $.clock.now()) - esta.inicio
    esta.ocupado = false
    if (actual !== esta) return
    if (pasado >= (esta.seVio ? Math.min(limite, REPETIR_MS + vuelta) : ESPERA_FILA_MS)) return detener($)
    // Se salta cuadros si va atrasado: la velocidad es siempre la real.
    const cuadro = esta.seVio ? Math.floor((pasado / 1000) * video.fps) % video.cuadros : 0
    if (esta.seVio && cuadro === esta.cuadro) return
    esta.ocupado = true
    const { deny } = await $.ui.blit({ requestId: fila, key: 'video', source: { file: rutaCuadro(video, cuadro), format: 'png' } })
    esta.ocupado = false
    if (deny) return
    esta.cuadro = cuadro
    // El tiempo cuenta desde que la fila está en pantalla.
    if (!esta.seVio) esta.inicio = await $.clock.now()
    esta.seVio = true
  }
  const esta: Reproduccion = {
    fila,
    ficha,
    inicio: ahora,
    cuadro: 0,
    seVio: false,
    ocupado: false,
    timer: $.clock.every(Math.round(1000 / video.fps), () => void avanzar()),
  }
  actual = esta
  $.ui.invalidate('ui.render')
}

const conVideo = (f: Ficha | null): f is Ficha & { video: Video } => f?.video !== undefined

const argumentosVideo = (ruta: string, desde?: number, duracion?: number) => [
  'video',
  ruta,
  ...(desde === undefined ? [] : [`--desde=${desde}`]),
  ...(duracion === undefined ? [] : [`--duracion=${duracion}`]),
]

// Llama al binario y convierte su salida en la respuesta de la herramienta.
async function correrVitrina($: EngineInterface, argumentos: string[]) {
  const corrida = await ejecutar($, argumentos)
  if (corrida.exitCode !== 0) return { deny: corrida.stderr.trim() || `vitrina terminó con código ${corrida.exitCode}` }

  const ficha = JSON.parse(corrida.stdout) as Ficha
  const recorte = ficha.completa ? `, recortada de ${ficha.completa.join('×')}` : ''
  // Las marcas a ojo pueden quedar corridas: que se pueda revisar.
  const revisar = ficha.base ? ` Por si quieres revisar cómo quedó: ${ficha.png}` : ''
  const antes = ficha.version_anterior ? `, junto a su versión anterior #${ficha.version_anterior.id}` : ''

  return {
    result: corrida.stdout.trim(),
    content: [{ type: 'text' as const, text: conVideo(ficha)
      ? `Video mostrado a la persona: #${ficha.id} (${tramoDe(ficha.video)}). Portada, por si quieres revisarla: ${ficha.png}`
      : `Mostrada a la persona: #${ficha.id} (${ficha.ancho}×${ficha.alto}${recorte})${antes}.${revisar}` }],
  }
}

export const register: Register = on => {
  let pistaEnviada = false
  registrarRevision(on)

  on('session.start', async ($, e, next) => {
    await $.command.register(COMANDO_REVISION)
    await $.tool.register({
      name: MOSTRAR,
      title: 'Mostrar imagen',
      description:
        'Muestra una imagen (PNG, JPG, WebP, GIF o BMP) a la persona dentro del chat de Claude Code. ' +
        'Úsala para enseñar capturas de validación, diseños o gráficos. Tú no recibes la imagen.',
      inputSchema: {
        type: 'object',
        properties: {
          ruta: { type: 'string', description: 'Ruta absoluta de la imagen' },
          titulo: { type: 'string', description: 'Pie corto: qué se ve o qué se validó' },
          anterior: {
            type: 'string',
            description: 'Id (#abc123…) de la versión anterior para mostrar antes/después; sin él se usa la última de la misma ruta',
          },
          marcas: {
            type: 'array',
            description:
              'Recuadros para señalar el cambio. Coordenadas en píxeles de la imagen original: mírala antes con Read y mide ahí el elemento (si Read dice que la redujo, corrige la escala). ' +
              'La imagen se recorta sola alrededor de las marcas y el archivo no se modifica. Si algo ya no está, marca la barra o la fila donde estaba, no el elemento que quedó en su lugar.',
            items: {
              type: 'object',
              properties: {
                x: { type: 'number', description: 'Borde izquierdo del elemento' },
                y: { type: 'number', description: 'Borde superior del elemento' },
                ancho: { type: 'number' },
                alto: { type: 'number' },
                color: { type: 'string', enum: ['azul', 'verde', 'rojo'], description: 'rojo para el error, verde para el resultado, azul (por defecto) para señalar' },
                texto: { type: 'string', description: 'Etiqueta de pocas palabras' },
              },
              required: ['x', 'y', 'ancho', 'alto'],
            },
          },
          completa: { type: 'boolean', description: 'Con marcas, la imagen entera en vez de solo la zona señalada' },
        },
        required: ['ruta'],
      },
      isDeferred: false,
    })
    await $.tool.register({
      name: CAPTURAR,
      title: 'Capturar pantalla',
      description:
        'Captura una página web con un Chromium sin ventana (no abre ni toca el navegador de la persona) y se la muestra dentro del chat. ' +
        'Úsala para validar interfaces: localhost, servicios *.torre, URLs o archivos HTML. Capturar otra vez la misma URL muestra antes y después.',
      inputSchema: {
        type: 'object',
        properties: {
          destino: { type: 'string', description: 'URL, host suelto (tareas.torre, localhost:3000) o ruta de un archivo HTML' },
          dispositivo: { type: 'string', enum: ['escritorio', 'movil'], description: 'escritorio (1280×800, por defecto) o movil (390×844)' },
          titulo: { type: 'string', description: 'Pie corto: qué se validó' },
          anterior: { type: 'string', description: 'Id (#abc123…) de la versión con la que comparar; sin él, la última captura de la misma URL' },
          elemento: { type: 'string', description: 'Selector CSS que debe aparecer antes de capturar (en Odoo con sesión, por defecto .o_action_manager)' },
          pagina_completa: { type: 'boolean', description: 'Toda la página con scroll, no solo la ventana' },
          completa: { type: 'boolean', description: 'Con algo resaltado, la ventana entera en vez de solo esa zona' },
          pasos: {
            type: 'array',
            description:
              'Acciones antes de capturar, en orden, para llegar a un estado que ninguna URL abre (un diálogo, un error, un formulario). ' +
              'Cada una es un objeto: {"clic": css}, {"clic_texto": "Guardar"} (botón, pestaña o enlace visible por su texto), ' +
              '{"escribir": {"en": css, "texto": "..."}}, {"elegir": {"en": css de un select, "valor": "..."}}, {"tecla": "Enter"}, ' +
              '{"esperar": css}, {"pausa": ms}, {"ir": url}, {"ocultar": css} (esconde lo que estorba, p. ej. el aviso .database_expiration_panel de Odoo), {"resaltar": css} o {"resaltar": {"en": css, "color": "azul|verde|rojo", "texto": "etiqueta corta"}} (recuadro para señalar el cambio; va al final, y la captura se recorta a esa zona). Nada se guarda salvo que un paso lo haga; el navegador se cierra al terminar.',
            items: { type: 'object' },
          },
          esperar: { type: 'number', description: 'Pausa extra tras la carga, en milisegundos (por defecto 400)' },
        },
        required: ['destino'],
      },
      isDeferred: false,
    })
    await $.tool.register({
      name: DIAGRAMA,
      title: 'Mostrar diagrama',
      description:
        'Dibuja un diagrama Mermaid (flowchart, sequenceDiagram, stateDiagram-v2, erDiagram, gantt...) y se lo muestra a la persona dentro del chat. ' +
        'Pasa `codigo`, o `ruta` a un .mmd o a un Markdown con bloques ```mermaid. Funciona sin internet. Si el código tiene un error, la respuesta dice cuál. ' +
        'Para que se lea bien en la terminal: pocos nodos, textos cortos y mejor horizontal (LR) que vertical.',
      inputSchema: {
        type: 'object',
        properties: {
          codigo: { type: 'string', description: 'Código Mermaid, sin las comillas ```' },
          ruta: { type: 'string', description: 'Ruta absoluta de un .mmd o un Markdown, en vez de `codigo`' },
          bloque: { type: 'number', description: 'Cuál de los diagramas del Markdown, si tiene varios (desde 1)' },
          titulo: { type: 'string', description: 'Pie corto. Con `codigo`, repetir el mismo título muestra antes y después' },
          tema: { type: 'string', enum: ['oscuro', 'claro'], description: 'oscuro por defecto' },
          anterior: { type: 'string', description: 'Id (#abc123…) de la versión con la que comparar' },
        },
      },
      isDeferred: false,
    })
    await $.tool.register({
      name: VIDEO,
      title: 'Mostrar video',
      description:
        'Reproduce un video (MP4, WebM, MKV, MOV...) o un GIF animado dentro del chat, sin sonido, con un botón para abrirlo en el reproductor. ' +
        'Úsala para enseñar una grabación de la interfaz o una animación. Muestra hasta 30 s; para otro tramo usa `desde` y `duracion`. Tú no recibes el video.',
      inputSchema: {
        type: 'object',
        properties: {
          ruta: { type: 'string', description: 'Ruta absoluta del video' },
          titulo: { type: 'string', description: 'Pie corto: qué se ve' },
          desde: { type: 'number', description: 'Segundo en el que empieza (0 por defecto)' },
          duracion: { type: 'number', description: 'Cuántos segundos mostrar (30 por defecto, 60 como máximo)' },
        },
        required: ['ruta'],
      },
      isDeferred: false,
    })
    await $.tool.register({
      name: 'iniciar_sesion_odoo',
      title: 'Iniciar sesión en Odoo',
      description:
        'Inicia sesión en un Odoo LOCAL de desarrollo por JSON-RPC, sin navegador, y guarda la cookie para que capturar_pantalla entre ya dentro. ' +
        'Solo usuarios de desarrollo (admin/admin por defecto), nunca credenciales reales de clientes. Basta una vez por servidor.',
      inputSchema: {
        type: 'object',
        properties: {
          url: { type: 'string', description: 'URL de Odoo, por ejemplo localhost:8069' },
          db: { type: 'string', description: 'Base de datos; sin ella, la única del servidor' },
          usuario: { type: 'string', description: 'Usuario de desarrollo (por defecto admin)' },
          clave: { type: 'string', description: 'Clave de desarrollo (por defecto admin)' },
        },
        required: ['url'],
      },
      isDeferred: false,
    })

    return next(e)
  })

  on('session.compact', ($, e, next) => {
    pistaEnviada = false

    return next(e)
  })

  // La pista solo tiene sentido donde las imágenes se dibujan: kitty, Ghostty,
  // o herdr abierto con `vitrina claude`.
  on('prompt.submit', async ($, e, next) => {
    const term = (await $.env.get('TERM')) ?? ''
    const programa = (await $.env.get('TERM_PROGRAM')) ?? ''
    const puente = (await $.env.get('VITRINA_PUENTE')) === '1'
    const dibuja = puente || term === 'xterm-kitty' || term === 'xterm-ghostty' || programa === 'ghostty'
    if (pistaEnviada || !dibuja || e.command) return next(e)
    pistaEnviada = true

    return next({ ...e, context: [...(e.context ?? []), PISTA] })
  })

  on('tool.run', { tool: 'mcp__vitrina__mostrar_imagen' }, async ($, e) => {
    const pedido = e as unknown as { ruta?: string; titulo?: string; anterior?: string; marcas?: unknown[]; completa?: boolean }
    if (!pedido.ruta) return { deny: 'Falta `ruta`.' }
    const argumentos = ['preparar', pedido.ruta]
    if (pedido.titulo) argumentos.push('--titulo', pedido.titulo)
    if (pedido.anterior) argumentos.push('--anterior', pedido.anterior)
    if (Array.isArray(pedido.marcas) && pedido.marcas.length > 0) argumentos.push('--marcas', JSON.stringify(pedido.marcas))
    if (pedido.completa === true) argumentos.push('--completa')

    return correrVitrina($, argumentos)
  })

  on('tool.run', { tool: 'mcp__vitrina__capturar_pantalla' }, async ($, e) => {
    const pedido = e as unknown as {
      destino?: string
      dispositivo?: string
      titulo?: string
      anterior?: string
      esperar?: number
      elemento?: string
      pagina_completa?: boolean
      completa?: boolean
      pasos?: unknown[]
    }
    if (!pedido.destino) return { deny: 'Falta `destino`.' }
    const argumentos = ['capturar', pedido.destino, '--dispositivo', pedido.dispositivo === 'movil' ? 'movil' : 'escritorio']
    if (pedido.titulo) argumentos.push('--titulo', pedido.titulo)
    if (pedido.anterior) argumentos.push('--anterior', pedido.anterior)
    if (typeof pedido.esperar === 'number' && pedido.esperar >= 0) argumentos.push('--esperar', String(Math.round(pedido.esperar)))
    if (pedido.elemento) argumentos.push('--elemento', pedido.elemento)
    if (pedido.pagina_completa === true) argumentos.push('--pagina-completa')
    if (pedido.completa === true) argumentos.push('--completa')
    if (Array.isArray(pedido.pasos) && pedido.pasos.length > 0) argumentos.push('--pasos', JSON.stringify(pedido.pasos))

    return correrVitrina($, argumentos)
  })

  on('tool.run', { tool: 'mcp__vitrina__mostrar_diagrama' }, async ($, e) => {
    const pedido = e as unknown as {
      codigo?: string
      ruta?: string
      bloque?: number
      titulo?: string
      tema?: string
      anterior?: string
    }
    if (!pedido.codigo === !pedido.ruta) return { deny: 'Pasa `codigo` o `ruta`, uno de los dos.' }
    // Con «=» para que un código que empiece por «-» (un front matter) no parezca otra opción.
    const argumentos = ['diagrama', ...(pedido.ruta ? [pedido.ruta] : [`--codigo=${pedido.codigo}`])]
    if (typeof pedido.bloque === 'number') argumentos.push('--bloque', String(Math.round(pedido.bloque)))
    if (pedido.titulo) argumentos.push(`--titulo=${pedido.titulo}`)
    if (pedido.tema === 'claro') argumentos.push('--tema', 'claro')
    if (pedido.anterior) argumentos.push('--anterior', pedido.anterior)

    return correrVitrina($, argumentos)
  })

  on('tool.run', { tool: 'mcp__vitrina__mostrar_video' }, async ($, e) => {
    const pedido = e as unknown as { tool_use_id: string; ruta?: string; titulo?: string; desde?: number; duracion?: number }
    if (!pedido.ruta) return { deny: 'Falta `ruta`.' }
    const argumentos = argumentosVideo(pedido.ruta, pedido.desde, pedido.duracion)
    if (pedido.titulo) argumentos.push(`--titulo=${pedido.titulo}`)
    const respuesta = await correrVitrina($, argumentos)
    // Empieza solo al mostrarse; al volver a una conversación vieja, no.
    const ficha = 'result' in respuesta ? fichaDe(respuesta.result) : null
    if (conVideo(ficha)) await reproducir($, pedido.tool_use_id, ficha)

    return respuesta
  })

  // El login no dibuja nada: responde en texto a qué quedó conectado.
  on('tool.run', { tool: 'mcp__vitrina__iniciar_sesion_odoo' }, async ($, e) => {
    const pedido = e as unknown as { url?: string; db?: string; usuario?: string; clave?: string }
    if (!pedido.url) return { deny: 'Falta `url`.' }
    const argumentos = ['login', pedido.url]
    if (pedido.db) argumentos.push('--db', pedido.db)
    if (pedido.usuario) argumentos.push('--usuario', pedido.usuario)
    if (pedido.clave) argumentos.push('--clave', pedido.clave)

    const home = (await $.env.get('HOME')) ?? ''
    const corrida = await $.process.run([`${home}/.cargo/bin/vitrina`, ...argumentos], { timeoutMs: 30_000 })
    if (corrida.exitCode !== 0) return { deny: corrida.stderr.trim() || `vitrina terminó con código ${corrida.exitCode}` }
    const datos = JSON.parse(corrida.stdout) as { origen: string; db: string; usuario: string }

    return { result: `Sesión iniciada en ${datos.origen} (base ${datos.db}, usuario ${datos.usuario}). capturar_pantalla ya entra con ella.` }
  })

  on('ui.render', { component: 'ToolResult' }, async ($, e, next) => {
    const ficha = ES_NUESTRA.test(e.props.tool) && !e.props.isErrored ? fichaDe(e.props.output) : null
    if (!ficha) return next(e)

    const { Box, Text, Image, Button } = $.ui.resolve(e)
    const { value: celdaDicha } = await $.state.get({ plugin: 'engine', key: 'cellPixels' })
    const celda = celdaDicha ?? CELDA_POR_DEFECTO
    const ancho = Math.min(COLUMNAS_MAX, Math.max(20, (e.viewport?.columns ?? 100) - 6))
    const titulo = ficha.titulo ?? nombreDe(ficha.origen)
    const previa = ficha.version_anterior

    if (conVideo(ficha)) {
      const { video } = ficha
      const caja = cajaPara(ficha, ancho, celda)
      const enMarcha = actual?.fila === e.requestId ? actual : null
      const alternar = async () => {
        if (enMarcha) return detener($)
        // Los cuadros de un video viejo pueden haberse borrado: se piden otra vez.
        const corrida = await ejecutar($, argumentosVideo(ficha.origen, video.desde, video.duracion))
        const nueva = corrida.exitCode === 0 ? fichaDe(corrida.stdout) : null
        if (conVideo(nueva)) await reproducir($, e.requestId, nueva)
        else $.ui.toast(corrida.stderr.trim() || 'vitrina: no pude preparar el video')
      }
      const abrir = async () => {
        const corrida = await $.process.run(['setsid', '-f', 'xdg-open', ficha.origen], { timeoutMs: 10_000 })
        if (corrida.exitCode !== 0) $.ui.toast('vitrina: no pude abrir el reproductor')
      }

      return (
        <Box flexDirection="column">
          <Text bold>{titulo}</Text>
          <Text dimColor>{`Video #${ficha.id} · ${tramoDe(video)}`}</Text>
          <Image
            key="video"
            source={{ file: enMarcha?.seVio ? rutaCuadro(enMarcha.ficha.video, enMarcha.cuadro) : ficha.png, format: 'png' }}
            columns={caja.columns}
            rows={caja.rows}
            alt={`Video: ${titulo}`}
          />
          <Box>
            <Button key="alternar" label={enMarcha ? '■ Detener' : '▶ Reproducir'} onPress={alternar} />
            <Text> </Text>
            <Button key="abrir" label="Abrir en el reproductor" onPress={abrir} />
          </Box>
        </Box>
      )
    }

    const filasMax = e.props.tool.endsWith(DIAGRAMA) ? FILAS_MAX : FILAS_IMAGEN
    const vista = (una: Entrada, columnas: number, rotulo: string) => {
      const caja = cajaPara(una, columnas, celda, filasMax)

      return (
        <Box flexDirection="column" marginRight={2}>
          <Text dimColor>{`${rotulo} #${una.id} · ${una.ancho}×${una.alto}${una.completa ? ` de ${una.completa.join('×')}` : ''}`}</Text>
          <Image source={{ file: una.png, format: 'png' }} columns={caja.columns} rows={caja.rows} alt={`${rotulo}: ${una.titulo ?? nombreDe(una.origen)}`} />
        </Box>
      )
    }

    // Antes y después lado a lado si caben y se leen; si no, uno debajo del otro.
    const esFranja = ficha.ancho / ficha.alto >= FRANJA
    const ladoALado = previa !== null && ancho >= 80 && !esFranja

    return (
      <Box flexDirection="column">
        <Text bold>{titulo}</Text>
        {previa === null && vista(ficha, ancho, 'Imagen')}
        {previa !== null && (
          <Box flexDirection={ladoALado ? 'row' : 'column'}>
            {vista(previa, ladoALado ? Math.floor((ancho - 2) / 2) : ancho, 'Antes')}
            {vista(ficha, ladoALado ? Math.floor((ancho - 2) / 2) : ancho, 'Ahora')}
          </Box>
        )}
      </Box>
    )
  })
}
