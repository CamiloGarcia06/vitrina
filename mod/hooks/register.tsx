// vitrina: Claude muestra imágenes en el chat.
//
// El mod solo dibuja. Preparar la imagen (leerla, reducirla, guardarla en el
// historial, enlazar la versión anterior) lo hace el binario `vitrina`, en
// Rust; aquí se le llama y se dibuja el PNG que deja con el elemento Image,
// que el terminal pinta con el protocolo gráfico de kitty. La imagen nunca
// llega al modelo: no gasta tokens.

import type { EngineInterface, Register } from 'claude-code'

const MOSTRAR = 'mostrar_imagen'
const CAPTURAR = 'capturar_pantalla'
const DIAGRAMA = 'mostrar_diagrama'
const ES_NUESTRA = /__(mostrar_imagen|capturar_pantalla|mostrar_diagrama)$/

// Lo que imprime `vitrina preparar` (ver src/historial.rs, `Entrada`).
type Entrada = {
  id: string
  png: string
  ancho: number
  alto: number
  origen: string
  titulo?: string
  anterior?: string
}
type Ficha = Entrada & { version_anterior: Entrada | null }

// Si el terminal no dice su tamaño de celda, una celda típica de kitty.
const CELDA_POR_DEFECTO = { width: 10, height: 21 }
const COLUMNAS_MAX = 110
const FILAS_MAX = 32

const PISTA =
  'vitrina: este terminal muestra imágenes dentro del chat. Para enseñar una página web (localhost, *.torre, un HTML) usa capturar_pantalla: ' +
  'captura con un Chromium sin ventana y la muestra en un paso, sin abrir ni tocar el navegador de la persona; no uses el navegador para esto. ' +
  'Para una imagen que ya existe en disco usa mostrar_imagen. ' +
  'Para explicar un flujo, una arquitectura o una secuencia con un diagrama usa mostrar_diagrama (Mermaid): un bloque ```mermaid escrito en la respuesta no se dibuja en la terminal. ' +
  'Odoo local (todos los proyectos usan localhost:8069): capturar_pantalla entra sola con admin/admin, detecta la base del proyecto que esté arriba y renueva la sesión si caduca o cambias de proyecto. ' +
  'Para llegar a algo que aparece tras una acción (un aviso, un diálogo) usa `pasos` en capturar_pantalla (clic_texto, escribir, esperar...). ' +
  'Solo si las credenciales no son admin/admin llama antes a iniciar_sesion_odoo. No escribas scripts de Playwright ni uses el navegador para esto. ' +
  'Después de un trabajo visual, o al validar una interfaz, muéstralo antes de decir que terminaste, en lugar de pedirle a la persona que abra el archivo o localhost. ' +
  'Para un arreglo visual muestra el antes y el después: captura la misma URL (o muestra la misma ruta) antes y después del cambio, y se enlazan solas. ' +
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
function cajaPara(e: Entrada, columnas: number, celda: { width: number; height: number }) {
  let cols = Math.max(1, Math.min(columnas, Math.ceil(e.ancho / celda.width)))
  let filas = Math.round((cols * celda.width * e.alto) / (e.ancho * celda.height))
  if (filas > FILAS_MAX) {
    filas = FILAS_MAX
    cols = Math.max(1, Math.round((filas * celda.height * e.ancho) / (e.alto * celda.width)))
  }
  return { columns: Math.min(cols, 255), rows: Math.max(1, Math.min(filas, 255)) }
}

// Llama al binario y convierte su salida en la respuesta de la herramienta.
async function correrVitrina($: EngineInterface, argumentos: string[]) {
  const home = (await $.env.get('HOME')) ?? ''
  const corrida = await $.process.run([`${home}/.cargo/bin/vitrina`, ...argumentos], { timeoutMs: 90_000 })
  if (corrida.exitCode !== 0) return { deny: corrida.stderr.trim() || `vitrina terminó con código ${corrida.exitCode}` }

  const ficha = JSON.parse(corrida.stdout) as Ficha
  const antes = ficha.version_anterior ? `, junto a su versión anterior #${ficha.version_anterior.id}` : ''

  return {
    result: corrida.stdout.trim(),
    content: [{ type: 'text' as const, text: `Mostrada a la persona: #${ficha.id} (${ficha.ancho}×${ficha.alto})${antes}.` }],
  }
}

export const register: Register = on => {
  let pistaEnviada = false

  on('session.start', async ($, e, next) => {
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
          pasos: {
            type: 'array',
            description:
              'Acciones antes de capturar, en orden, para llegar a un estado que ninguna URL abre (un diálogo, un error, un formulario). ' +
              'Cada una es un objeto: {"clic": css}, {"clic_texto": "Guardar"} (botón, pestaña o enlace visible por su texto), ' +
              '{"escribir": {"en": css, "texto": "..."}}, {"elegir": {"en": css de un select, "valor": "..."}}, {"tecla": "Enter"}, ' +
              '{"esperar": css}, {"pausa": ms}, {"ir": url}, {"ocultar": css} (esconde lo que estorba, p. ej. el aviso .database_expiration_panel de Odoo). Nada se guarda salvo que un paso lo haga; el navegador se cierra al terminar.',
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

  // La pista solo tiene sentido donde las imágenes se dibujan (kitty o Ghostty).
  on('prompt.submit', async ($, e, next) => {
    const term = (await $.env.get('TERM')) ?? ''
    const programa = (await $.env.get('TERM_PROGRAM')) ?? ''
    const dibuja = term === 'xterm-kitty' || term === 'xterm-ghostty' || programa === 'ghostty'
    if (pistaEnviada || !dibuja || e.command) return next(e)
    pistaEnviada = true

    return next({ ...e, context: [...(e.context ?? []), PISTA] })
  })

  on('tool.run', { tool: 'mcp__vitrina__mostrar_imagen' }, async ($, e) => {
    const pedido = e as unknown as { ruta?: string; titulo?: string; anterior?: string }
    if (!pedido.ruta) return { deny: 'Falta `ruta`.' }
    const argumentos = ['preparar', pedido.ruta]
    if (pedido.titulo) argumentos.push('--titulo', pedido.titulo)
    if (pedido.anterior) argumentos.push('--anterior', pedido.anterior)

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
      pasos?: unknown[]
    }
    if (!pedido.destino) return { deny: 'Falta `destino`.' }
    const argumentos = ['capturar', pedido.destino, '--dispositivo', pedido.dispositivo === 'movil' ? 'movil' : 'escritorio']
    if (pedido.titulo) argumentos.push('--titulo', pedido.titulo)
    if (pedido.anterior) argumentos.push('--anterior', pedido.anterior)
    if (typeof pedido.esperar === 'number' && pedido.esperar >= 0) argumentos.push('--esperar', String(Math.round(pedido.esperar)))
    if (pedido.elemento) argumentos.push('--elemento', pedido.elemento)
    if (pedido.pagina_completa === true) argumentos.push('--pagina-completa')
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

    const { Box, Text, Image } = $.ui.resolve(e)
    const { value: celdaDicha } = await $.state.get({ plugin: 'engine', key: 'cellPixels' })
    const celda = celdaDicha ?? CELDA_POR_DEFECTO
    const ancho = Math.min(COLUMNAS_MAX, Math.max(20, (e.viewport?.columns ?? 100) - 6))
    const titulo = ficha.titulo ?? nombreDe(ficha.origen)
    const previa = ficha.version_anterior

    const vista = (una: Entrada, columnas: number, rotulo: string) => {
      const caja = cajaPara(una, columnas, celda)

      return (
        <Box flexDirection="column" marginRight={2}>
          <Text dimColor>{`${rotulo} #${una.id} · ${una.ancho}×${una.alto}`}</Text>
          <Image source={{ file: una.png, format: 'png' }} columns={caja.columns} rows={caja.rows} alt={`${rotulo}: ${una.titulo ?? nombreDe(una.origen)}`} />
        </Box>
      )
    }

    // Antes y después lado a lado si caben; si no, uno debajo del otro.
    const ladoALado = previa !== null && ancho >= 80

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
