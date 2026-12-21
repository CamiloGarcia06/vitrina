// /revision: lo que cambió en la rama, en un panel al lado del chat.
//
// `vitrina revision` (src/revision.rs) junta el diff y la spec de nybo; aquí se
// dibujan dos pantallas: la lista y el diff de un archivo. Solo lee.
//
// Las teclas son atajos de botones: valen mientras el panel tiene el foco. Esc
// lo cierra el motor desde cualquiera de las dos.

import type { EngineInterface, Register } from 'claude-code'

const PANEL = 'revision'

type Prueba = { id: string; hecha: boolean; texto: string }
type Requisito = { id: string; titulo: string; pruebas: Prueba[] }
type Spec = { titulo: string; estado: string | null; ciclo: string | null; requisitos: Requisito[] }
type Archivo = {
  ruta: string
  antes?: string
  estado: 'nuevo' | 'cambiado' | 'borrado' | 'renombrado'
  mas: number
  menos: number
  binario: boolean
  nybo: boolean
  suelto: boolean
  diff: string
  cortado: boolean
}
// Lo que imprime `vitrina revision` (ver src/revision.rs, `Revision`).
type Revision = { repo: string; rama: string | null; base: string; spec: Spec | null; archivos: Archivo[] }

type Grupo = 'rama' | 'nybo' | 'sueltos'
const GRUPOS: { id: Grupo; titulo: string; tecla?: string }[] = [
  { id: 'rama', titulo: 'Archivos' },
  { id: 'nybo', titulo: 'Archivos de nybo', tecla: 'y' },
  { id: 'sueltos', titulo: 'Sin seguimiento de git', tecla: 's' },
]
const grupoDe = (a: Archivo): Grupo => (a.suelto ? 'sueltos' : a.nybo ? 'nybo' : 'rama')

const LETRA = { nuevo: 'A', cambiado: 'M', borrado: 'D', renombrado: 'R' } as const
const COLOR = { nuevo: 'success', cambiado: 'warning', borrado: 'error', renombrado: 'suggestion' } as const

// Lo que se está revisando. Se pide de nuevo con cada /revision.
let revision: Revision | null = null
let abierto: string | null = null
let desplegados = new Set<Grupo>()
// La clave del botón con el foco, para mover la selección con las flechas.
let enfocado: string | null = null

const claveDe = (ruta: string) => `archivo:${ruta}`
const plural = (n: number, uno: string, varios: string) => `${n} ${n === 1 ? uno : varios}`

// Una ruta larga se corta por la izquierda: el nombre del archivo es lo que importa.
const acortar = (ruta: string, columnas: number) => (ruta.length <= columnas ? ruta : `…${ruta.slice(1 - columnas)}`)

// Las claves de los botones de la lista, en el orden en que se dibujan.
const clavesDeLista = (archivos: Archivo[]) =>
  GRUPOS.flatMap(grupo => {
    const suyos = archivos.filter(a => grupoDe(a) === grupo.id)
    const cabecera = grupo.tecla !== undefined && suyos.length > 0 ? [`grupo:${grupo.id}`] : []

    return [...cabecera, ...(desplegados.has(grupo.id) ? suyos.map(a => claveDe(a.ruta)) : [])]
  })

// Mover la ventana o el foco es un detalle: si no se puede, el panel sigue.
const desplazar = ($: EngineInterface, to: 'start' | { key: string }) => $.ui.scroll({ to, in: PANEL }).catch(() => undefined)
async function enfocar($: EngineInterface, key: string) {
  await $.ui.focus({ requestId: PANEL, key }).catch(() => undefined)
  enfocado = key
  await desplazar($, { key })
}

async function mostrar($: EngineInterface, ruta: string | null) {
  const anterior = abierto
  abierto = ruta
  $.ui.invalidate('ui.render')
  // Al volver, el foco queda en el archivo que se estaba viendo.
  if (ruta === null && anterior !== null) await enfocar($, claveDe(anterior))
  else await desplazar($, 'start')
}

export const COMANDO_REVISION = {
  name: 'revision',
  description: 'Revisar lo que cambió en la rama: requisitos, pruebas y diff',
  argumentHint: '[carpeta]',
  immediate: true,
  isTerminalOnly: true,
} as const

// La llama el `register` de register.tsx: un plugin solo puede tener un módulo.
export function registrarRevision(on: Parameters<Register>[0]) {
  on('command.run', { command: 'revision' }, async ($, e) => {
    const home = (await $.env.get('HOME')) ?? ''
    const carpeta = e.args.trim().replace(/^~(?=\/|$)/, home) || '.'
    const corrida = await $.process.run([`${home}/.cargo/bin/vitrina`, 'revision', '--', carpeta], { timeoutMs: 30_000 })
    if (corrida.exitCode !== 0) return { text: corrida.stderr.trim().replace(/^vitrina: /, '') || `vitrina terminó con código ${corrida.exitCode}`, isTextDisplayOnly: true }

    const nueva = JSON.parse(corrida.stdout) as Revision
    if (nueva.archivos.length === 0) return { text: `Sin cambios frente a ${nueva.base}.`, isTextDisplayOnly: true }
    revision = nueva
    abierto = null
    enfocado = null
    // Si no hay nada más que ver, los grupos plegados se abren solos.
    desplegados = new Set(nueva.archivos.some(a => grupoDe(a) === 'rama') ? ['rama'] : ['rama', 'nybo', 'sueltos'])
    $.ui.invalidate('ui.render')
    // Todo el ancho que da el motor a un panel lateral: un diff lo necesita.
    const columns = Math.max(24, Math.floor(e.presentation.columns * 0.45))
    await $.ui.open({ id: PANEL, title: 'Revisión', focus: true, closeOnEscape: true, columns })

    return {}
  })

  on('ui.focus', { requestId: PANEL }, ($, e, next) => {
    // Al redibujar, el motor avisa un foco vacío: se conserva el último.
    if (e.element !== undefined) enfocado = e.element

    return next(e)
  })

  // Si la lista no cabe, el motor usa las flechas para desplazarla. Aquí mueven
  // la selección, como cuando cabe; en los extremos, y en el diff, desplazan.
  // La rueda del ratón trae `pointer` y se deja igual.
  on('ui.scroll', { requestId: PANEL }, ($, e, next) => {
    if (!revision || abierto !== null || e.origin.kind !== 'person' || e.pointer || Math.abs(e.by) !== 1) return next(e)
    const claves = clavesDeLista(revision.archivos)
    const destino = claves[claves.indexOf(enfocado ?? '') + e.by]
    if (destino === undefined) return next(e)
    void enfocar($, destino)

    return {}
  })

  on('ui.render', { component: 'Pane', requestId: PANEL }, ($, e, next) => {
    if (!revision) return next(e)
    const { Box, Text, Button, Code } = $.ui.resolve(e)
    const { repo, rama, base, spec, archivos } = revision
    const ancho = e.props.bodyColumns

    const cuenta = (a: Archivo) =>
      a.binario ? (
        <Text dimColor> binario</Text>
      ) : (
        <Text>
          <Text color="success">{` +${a.mas}`}</Text>
          <Text color="error">{` -${a.menos}`}</Text>
        </Text>
      )

    const actual = archivos.find(a => a.ruta === abierto)
    if (actual) {
      const hermanos = archivos.filter(a => grupoDe(a) === grupoDe(actual))
      const i = hermanos.indexOf(actual)
      const mover = (paso: number) => () => mostrar($, hermanos[(i + paso + hermanos.length) % hermanos.length]!.ruta)

      return (
        <Box flexDirection="column">
          <Box>
            <Text bold>{acortar(actual.ruta, ancho - 30)}</Text>
            {cuenta(actual)}
            <Text dimColor>{` · ${i + 1} de ${hermanos.length}`}</Text>
          </Box>
          {actual.antes !== undefined && <Text dimColor>{`antes: ${actual.antes}`}</Text>}
          {actual.cortado && <Text color="warning">El diff es muy largo y no se muestra entero.</Text>}
          <Box overflowY="scroll" flexDirection="column" paddingRight={3} marginTop={1}>
            {actual.diff === '' ? (
              <Text dimColor>{actual.binario ? 'Archivo binario: no hay texto que comparar.' : 'Sin cambios de texto que mostrar.'}</Text>
            ) : (
              <Code source={actual.diff} path={actual.ruta} format="diff" />
            )}
          </Box>
          <Box marginTop={1}>
            <Button key="volver" hotkey="v" label="volver" plain autoFocus onPress={() => mostrar($, null)} />
            <Text>{'   '}</Text>
            <Button key="siguiente" hotkey="n" label="siguiente" plain onPress={mover(1)} />
            <Text>{'   '}</Text>
            <Button key="anterior" hotkey="p" label="anterior" plain onPress={mover(-1)} />
            <Text dimColor>{'   ↑↓ desplazar · esc cerrar'}</Text>
          </Box>
        </Box>
      )
    }

    const pruebas = spec?.requisitos.flatMap(r => r.pruebas) ?? []
    const hechas = pruebas.filter(p => p.hecha).length
    const datos = [
      spec?.estado && `estado ${spec.estado}`,
      spec?.ciclo && `ciclo ${spec.ciclo}`,
      pruebas.length > 0 && `${hechas} de ${plural(pruebas.length, 'prueba', 'pruebas')}`,
    ].filter(Boolean)
    const primero = archivos.find(a => desplegados.has(grupoDe(a)))

    return (
      <Box flexDirection="column">
        <Text bold>{spec?.titulo || repo}</Text>
        <Text dimColor>{acortar(rama ?? 'sin rama', ancho)}</Text>
        <Text dimColor>{`${repo} · contra ${base}`}</Text>
        {datos.length > 0 && <Text dimColor>{datos.join(' · ')}</Text>}
        <Box overflowY="scroll" flexDirection="column" paddingRight={3} marginTop={1}>
          {spec !== null && spec.requisitos.length > 0 && (
            <Box flexDirection="column" marginBottom={1}>
              <Text bold>Requisitos</Text>
              {spec.requisitos.map(r => {
                const listo = r.pruebas.length > 0 && r.pruebas.every(p => p.hecha)

                return (
                  <Box key={r.id} flexDirection="column">
                    <Text>
                      <Text color={listo ? 'success' : 'warning'}>{listo ? '✓ ' : '○ '}</Text>
                      {`${r.id} ${r.titulo}`}
                    </Text>
                    {r.pruebas.map(p => (
                      <Text key={p.id} dimColor wrap="truncate-end">{`    ${p.hecha ? '✓' : '○'} ${p.id} ${p.texto}`}</Text>
                    ))}
                  </Box>
                )
              })}
            </Box>
          )}
          {GRUPOS.map(grupo => {
            const suyos = archivos.filter(a => grupoDe(a) === grupo.id)
            if (suyos.length === 0) return null
            const visto = desplegados.has(grupo.id)
            const alternar = () => {
              if (!desplegados.delete(grupo.id)) desplegados.add(grupo.id)
              $.ui.invalidate('ui.render')
            }

            return (
              <Box key={grupo.id} flexDirection="column" marginBottom={1}>
                {grupo.tecla === undefined ? (
                  <Text bold>{`${grupo.titulo} (${suyos.length})`}</Text>
                ) : (
                  <Button key={`grupo:${grupo.id}`} hotkey={grupo.tecla} label={`${visto ? '▾' : '▸'} ${grupo.titulo} (${suyos.length})`} plain onPress={alternar} />
                )}
                {visto &&
                  suyos.map(a => (
                    <Box key={a.ruta}>
                      <Text color={COLOR[a.estado]}>{`${LETRA[a.estado]} `}</Text>
                      <Button
                        key={claveDe(a.ruta)}
                        label={acortar(a.ruta, ancho - 22)}
                        plain
                        autoFocus={a === primero ? true : undefined}
                        onPress={() => mostrar($, a.ruta)}
                      />
                      {cuenta(a)}
                    </Box>
                  ))}
              </Box>
            )
          })}
        </Box>
        <Text dimColor>↑↓ mover · enter ver el diff · esc cerrar</Text>
      </Box>
    )
  })
}
