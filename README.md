# vitrina

**Imágenes, capturas de pantalla, diagramas y videos dentro del chat de Claude Code.**

Cuando Claude cambia una interfaz, lo normal es que te pida abrir el navegador para revisarla. Con vitrina, Claude captura la página y te la muestra en la misma conversación, con el antes y el después.

- **Muestra imágenes del disco:** PNG, JPG, WebP, GIF y BMP.
- **Reproduce videos y GIF animados:** sin sonido, a velocidad real, con un botón para abrirlos en tu reproductor.
- **Captura páginas web:** una URL, `localhost` o un archivo HTML, en tamaño de escritorio o móvil. Usa un Chromium sin ventana y no toca tu navegador.
- **Dibuja diagramas Mermaid:** flujos, secuencias, estados y los demás tipos, sin conexión a internet.
- **Compara versiones:** si capturas otra vez la misma página, ves el antes y el después.
- **Señala el cambio:** un recuadro con una etiqueta corta, y la imagen recortada a esa zona para que se lea en el chat.
- **Llega a lo que no tiene URL:** hace clics, escribe y espera antes de capturar, por ejemplo para mostrar un diálogo de error.
- **Graba demostraciones:** a partir de un ticket o una funcionalidad, un video corto con títulos y recuadros.
- **Entra en Odoo local:** inicia sesión en tu entorno de desarrollo antes de capturar.

La imagen la ves tú, no el modelo: Claude solo recibe una línea de texto con el resultado, así que la imagen no gasta tokens.

## Instalación

### 1. Requisitos

| Necesitas | Para qué |
|---|---|
| [kitty](https://sw.kovidgoyal.net/kitty/) o [Ghostty](https://ghostty.org/) | Dibujar las imágenes en la terminal |
| Claude Code 2.1.286 o posterior | Cargar el mod |
| [Rust](https://rustup.rs/) 1.88 o posterior | Compilar el programa |
| Chromium o Google Chrome | Capturar páginas y dibujar diagramas (no hace falta para mostrar imágenes del disco) |
| ffmpeg | Reproducir y grabar videos (opcional) |
| Docker | Copiar un Odoo para grabar sin tocar el original (opcional) |

Está probado en Linux con kitty. Si trabajas dentro de [herdr](https://herdr.dev), mira [cómo abrir Claude Code](#herdr).

### 2. Compila el programa

```sh
git clone https://github.com/CamiloGarcia06/vitrina.git
cd vitrina
cargo install --path .
```

El programa queda en `~/.cargo/bin/vitrina`. El mod lo busca en esa ruta, así que no hace falta tenerla en el `PATH`.

### 3. Carga el mod en Claude Code

**Para probarlo en una sola sesión**, desde la carpeta del repositorio:

```sh
claude --plugin-dir mod
```

**Para tenerlo en todas tus sesiones**, agrega esto a `~/.claude/settings.json` con la ruta absoluta de tu copia y abre una sesión nueva:

```json
{
  "env": {
    "CLAUDE_CODE_PLUGIN_DIRS": "/ruta/a/vitrina/mod"
  }
}
```

### 4. Comprueba que funciona

Abre Claude Code en kitty o Ghostty y escribe:

> Captura https://example.com y muéstramela

La página debe aparecer en el chat.

## Uso

Pídeselo a Claude con tus palabras:

> Muéstrame `~/Imágenes/logo.png`

> Captura `localhost:3000` en móvil

> Arregla el margen del encabezado y muéstrame el antes y el después

> Explícame con un diagrama cómo funciona el inicio de sesión

> Muéstrame el segundo diagrama de `docs/plan.md`

> Reproduce `~/Videos/demo.mp4` desde el segundo 40

> Abre el formulario, guarda sin llenar nada y muéstrame el error

> Hazme un video de cómo funciona el ticket ABC-123

En kitty y Ghostty, vitrina también le indica a Claude que te muestre el resultado después de un trabajo visual, sin que se lo pidas.

### Herramientas que recibe Claude

| Herramienta | Qué hace |
|---|---|
| `mostrar_imagen` | Muestra una imagen del disco |
| `capturar_pantalla` | Captura una página y la muestra |
| `mostrar_diagrama` | Dibuja un diagrama Mermaid y lo muestra |
| `mostrar_video` | Reproduce un video o un GIF animado |
| `iniciar_sesion_odoo` | Guarda la sesión de un Odoo de desarrollo |

### Desde la terminal

El programa también funciona sin Claude. No dibuja nada: guarda la imagen e imprime su ficha en JSON.

```sh
vitrina preparar foto.webp --titulo "Logo nuevo"
vitrina preparar antes.png --marcas '[{"x":300,"y":113,"ancho":108,"alto":33,"color":"rojo","texto":"Sobra"}]'
vitrina capturar localhost:3000 --dispositivo movil
vitrina capturar https://example.com --pagina-completa
vitrina diagrama flujo.mmd
vitrina diagrama docs/plan.md --bloque 2 --tema claro
vitrina diagrama --codigo 'flowchart LR; A --> B' --titulo "Flujo"
vitrina video demo.mp4 --desde 40 --duracion 20
vitrina historial -n 5
vitrina demo guion.json --salida demo.mp4
vitrina claude
```

Si la terminal no encuentra `vitrina`, usa `~/.cargo/bin/vitrina`.

<details>
<summary><strong>Opciones de <code>vitrina capturar</code></strong></summary>

| Opción | Qué hace |
|---|---|
| `--dispositivo escritorio\|movil` | 1280×800 (por defecto) o 390×844 a doble resolución |
| `--pagina-completa` | Captura toda la página, hasta 12.000 px de alto |
| `--elemento <css>` | Espera hasta 30 s a que aparezca ese elemento |
| `--esperar <ms>` | Pausa extra antes de capturar (400 por defecto) |
| `--pasos <json>` | Acciones antes de capturar |
| `--completa` | Con algo resaltado, la ventana entera en vez de solo esa zona |
| `--titulo <texto>` | Título de la imagen |
| `--anterior <id>` | Compara con una imagen concreta del historial |

</details>

<details>
<summary><strong>Pasos antes de capturar</strong></summary>

Los pasos son una lista JSON y se ejecutan en orden:

```sh
vitrina capturar localhost:3000/registro --pasos '[
  {"escribir": {"en": "input[name=correo]", "texto": "sin-arroba"}},
  {"clic_texto": "Guardar"},
  {"esperar": ".error"}
]'
```

| Paso | Qué hace |
|---|---|
| `{"clic": "css"}` | Clic en un elemento |
| `{"clic_texto": "Guardar"}` | Clic en el botón, enlace o pestaña con ese texto |
| `{"escribir": {"en": "css", "texto": "..."}}` | Escribe en un campo |
| `{"elegir": {"en": "css", "valor": "..."}}` | Elige una opción de un `<select>` |
| `{"tecla": "Enter"}` | Pulsa una tecla |
| `{"esperar": "css"}` | Espera a que aparezca un elemento |
| `{"pausa": 500}` | Espera ese tiempo, en milisegundos |
| `{"ir": "url"}` | Va a otra página |
| `{"ocultar": "css"}` | Esconde algo que estorba |
| `{"resaltar": "css"}` | Dibuja un recuadro azul alrededor de un elemento |
| `{"resaltar": {"en": "css", "color": "verde", "texto": "Nuevo"}}` | Lo mismo en `azul`, `verde` o `rojo`, con una etiqueta |

Los clics son reales: si un paso guarda o borra algo en la página, el cambio queda hecho.

</details>

## Señalar el cambio

Claude recuadra lo que cambió y le pone una etiqueta: rojo para un error, verde para el resultado y azul para solo señalar. La imagen se recorta a esa zona, con algo de contexto.

- **En una captura**, con el paso `resaltar`. La posición sale de la página, así que es exacta.
- **En una imagen del disco**, con `marcas`: Claude la mira y calcula dónde va cada recuadro, que puede quedar corrido unos píxeles.

El mod incluye la skill `evidencia-visual`, que Claude usa cuando pides las capturas de un ticket: elige las que prueban el cambio, señala cada una y te las muestra en orden.

El archivo original no se modifica. Si quieres ver la imagen entera, pídela completa. Una captura con `--pagina-completa` no se recorta.

## Revisar los cambios de una rama

`/revision` abre un panel al lado del chat con lo que cambió frente a la rama base, también lo que aún no tiene commit. Si estás en otra carpeta, pásale la del repositorio: `/revision ~/proyectos/saludos`.

Si el repositorio usa nybo, muestra también los requisitos de la spec de esa rama y qué pruebas están hechas. Los archivos de `.nybo/` y los que git no sigue van en grupos plegados.

| Tecla | Qué hace |
|---|---|
| `↑` `↓` | Mover la selección; en un diff, desplazar |
| `Enter` | Ver el diff del archivo |
| `n` `p` | Archivo siguiente o anterior |
| `v` | Volver a la lista |
| `y` `s` | Mostrar u ocultar los archivos de nybo y los que git no sigue |
| `Esc` | Cerrar |

Las teclas valen mientras el panel tiene el foco. Para volver a él desde el chat, haz clic en el panel o pulsa `Ctrl+X` y luego `Tab`. En una ventana de menos de 110 columnas se abre encima del cuadro de texto.

El panel solo lee: no cambia nada en el repositorio.

## Videos de demostración

Pídele a Claude un video de un ticket, de una funcionalidad o de un arreglo. El mod incluye la skill `video-demo`, que le explica cómo hacerlo: lee el cambio, escribe un guion corto, lo graba, revisa las escenas y te muestra el video. Si es un Odoo en Docker, graba sobre una copia.

El guion es un JSON. Cada escena es una captura real con un título arriba:

```json
{
  "base": "localhost:8169",
  "ocultar": [".database_expiration_panel"],
  "escenas": [
    {
      "texto": "La vendedora ve el botón nuevo",
      "usuario": "vendedora",
      "pagina": "/odoo/sales/12",
      "pasos": [{"resaltar": "button[name=action_aprobar]"}]
    }
  ]
}
```

```sh
vitrina demo guion.json --salida demo.mp4
vitrina demo guion.json --salida demo.mp4 --desde 3   # corrige desde la escena 3
vitrina demo guion.json --salida demo.mp4 --hasta 2   # para en la 2, sin armar el video
```

Con `--hasta` y `--desde` puedes grabar el antes y el después de un arreglo en dos copias distintas, una sin el arreglo y otra con él, y unirlos en un solo video.

`usuario` y `clave` son opcionales y solo sirven en Odoo; sin `clave`, usa `admin`. Cada escena dura 3,5 segundos, o lo que diga `segundos`. El video puede durar hasta 60.

### Copia de un Odoo en Docker

```sh
vitrina copia subir --web mi-odoo --base mi_base
vitrina copia bajar
```

`subir` levanta otro Odoo en `localhost:8169` con una copia de la base y de los archivos, y `bajar` lo borra todo. En la copia, el correo y las tareas programadas están apagados y **todos los usuarios entran con la clave `admin`**; solo se abre en tu equipo. El código se monta de solo lectura.

| Opción de `subir` | Qué hace |
|---|---|
| `--web <contenedor>` | El Odoo que se copia; puede estar apagado |
| `--base <nombre>` | La base de datos que se copia |
| `--bd <contenedor>` | El PostgreSQL, si no está en el mismo docker compose |
| `--montar <carpeta>:<destino>` | Usa otra carpeta en un montaje, por ejemplo el código de otra rama |
| `--actualizar <módulos>` | Actualiza esos módulos al arrancar |
| `--puerto <n>` | Otro puerto |

> [!WARNING]
> Solo se apagan el correo y las tareas programadas. Si un botón llama a un servicio externo (pagos, facturación electrónica, una API), también lo hará en la copia.

## herdr

Dentro de herdr, abre Claude Code así:

```sh
vitrina claude            # acepta las mismas opciones que claude
```

herdr sabe dibujar imágenes, pero se identifica con un nombre que Claude Code no reconoce, y entonces solo ves el texto. `vitrina claude` corrige ese nombre y deja pasar todo lo demás. En cualquier otra terminal ejecuta `claude` directamente, así que puedes dejarlo como alias:

```sh
alias claude='vitrina claude'
```

## Cómo funciona

```mermaid
flowchart LR
    C[Claude Code] -->|pide mostrar o capturar| M["Mod (TSX)"]
    M -->|ejecuta| V["vitrina (Rust)"]
    V <-->|controla| N[Chromium sin ventana]
    V -->|guarda| H[("PNG e historial")]
    V -->|ficha en JSON| M
    M -->|dibuja| T[kitty o Ghostty]
```

1. Claude llama a una de las herramientas que registra el mod.
2. El mod ejecuta el programa `vitrina`. Para capturar o dibujar un diagrama, este abre un Chromium con un perfil temporal. En una captura, espera a que la página cargue, ejecuta los pasos y toma la imagen. Los diagramas los dibuja Mermaid, que va incluido en el programa.
3. El programa convierte la imagen a PNG, la reduce si pasa de 2400 px de ancho, la guarda en el historial y busca la versión anterior de la misma página, archivo o diagrama. Un diagrama escrito en el chat se reconoce por su título.
4. El mod dibuja el resultado en el chat con el protocolo gráfico de kitty. Si hay una versión anterior, muestra las dos: lado a lado si caben, o una debajo de la otra.

### Videos

`ffmpeg` convierte el video en una serie de imágenes y el mod las cambia en el chat, unas 10 por segundo.

- Muestra hasta 30 segundos. Puedes pedir otro tramo, de 60 segundos como máximo.
- Empieza solo, se repite durante un minuto más o menos y se detiene. Los botones **Reproducir** y **Detener** lo controlan; para pulsarlos con el ratón, usa Claude Code en pantalla completa (`"tui": "fullscreen"` en `settings.json`).
- **Abrir en el reproductor** abre el archivo original, con sonido, en tu programa predeterminado (en Linux).

El mod solo dibuja; el trabajo con archivos, el navegador y las sesiones está en Rust.

### Dónde guarda las cosas

Todo queda en tu equipo, en `~/.local/state/vitrina/`:

| Ruta | Contenido |
|---|---|
| `*.png` | Las imágenes mostradas |
| `capturas/` | La última captura de cada página y dispositivo |
| `diagramas/` | La última versión de cada diagrama |
| `videos/` | Los cuadros de los últimos 5 videos |
| `demos/` | Las capturas de cada guion |
| `copia.json`, `copia.conf` | La copia de Odoo que esté arriba; el `.conf` trae la clave de su base de datos |
| `historial.jsonl` | El registro de imágenes |
| `sesiones.json` | Las sesiones de Odoo |

Salvo los cuadros de los videos viejos, vitrina no borra nada. Puedes borrar la carpeta cuando quieras; perderás el historial y las sesiones guardadas.

| Variable | Qué cambia |
|---|---|
| `VITRINA_DIR` | La carpeta donde guarda todo |
| `VITRINA_CHROMIUM` | El ejecutable de Chromium o Chrome |

## Odoo

Si la página es de un Odoo local sin sesión guardada, vitrina intenta entrar con `admin`/`admin`. Solo lo hace en tu equipo o en una red privada, nunca en un servidor público. Guarda una sesión por servidor y base de datos, y la renueva cuando caduca. Si usas otras credenciales o hay varias bases:

```sh
vitrina login localhost:8069 --db mi_base --usuario demo --clave demo
```

> [!WARNING]
> Úsalo solo con entornos de desarrollo. El usuario y la clave se guardan **sin cifrar** en `sesiones.json`, que solo tu usuario puede leer.

## Si algo falla

| Qué pasa | Qué revisar |
|---|---|
| No aparece la imagen | Que la terminal sea kitty o Ghostty; en herdr, abre Claude con `vitrina claude` |
| Claude no tiene las herramientas | Que la ruta en `CLAUDE_CODE_PLUGIN_DIRS` sea absoluta y termine en `/mod`; luego abre una sesión nueva |
| No encuentra el programa | Que exista `~/.cargo/bin/vitrina`; si no, repite `cargo install --path .` |
| «no encuentro Chromium» | Instálalo o pon su ruta en `VITRINA_CHROMIUM` |
| «no cargó … (¿el servidor está arriba?)» | Que la página abra en tu navegador |

## Desarrollo

```sh
cargo test                # pruebas del programa
claude plugin test mod    # pruebas del dibujo
```

| Carpeta | Contenido |
|---|---|
| `src/` | El programa en Rust: capturas, diagramas, videos, pasos, sesiones e historial |
| `mod/` | El mod de Claude Code en TSX |
| `assets/fuente/` | Liberation Sans Bold, para las etiquetas |
| `assets/mermaid/` | [Mermaid](https://mermaid.js.org/) 12.4.1, sin cambios |

Después de cambiar algo en `src/`, repite `cargo install --path .` para que el mod use la versión nueva.

## Créditos

La idea viene de [claude-show-your-work](https://github.com/iamumeransari/claude-show-your-work).

## Licencia

[MIT](LICENSE). Mermaid se distribuye con su propia [licencia MIT](assets/mermaid/LICENSE), y la letra de las etiquetas, Liberation Sans, con la [SIL Open Font License](assets/fuente/LICENSE).
