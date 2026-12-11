# vitrina

Claude te muestra imágenes dentro del chat de Claude Code: capturas de validación, diseños, gráficos. Idea tomada de [claude-show-your-work](https://github.com/iamumeransari/claude-show-your-work), hecha con tecnología propia.

```
Claude ──mostrar_imagen──▶ mod (TSX) ──▶ vitrina preparar (Rust) ──▶ PNG + historial
                              │
                              └── Image ──▶ kitty (protocolo gráfico) ──▶ la ves en el chat
```

- **`src/` — binario `vitrina` (Rust).** Todo el trabajo con archivos: lee PNG/JPG/WebP/GIF/BMP, reduce a 2400 px de ancho como máximo, guarda el PNG y una línea en `~/.local/state/vitrina/historial.jsonl`, y enlaza la versión anterior (la última de la misma ruta, o la que se pida por id). Salida en JSON.
- **`vitrina capturar <url>`** captura una página con Chromium sin ventana: perfil propio y temporal, sin extensiones, nada en pantalla, el navegador de la persona intacto. Escritorio (1280×800) o móvil (390×844 a 2×). La captura vive en una ruta fija por URL y dispositivo, así que capturar otra vez la misma página da antes y después solo. `VITRINA_CHROMIUM` cambia el ejecutable.
- **`vitrina login <url>`** inicia sesión en un Odoo local por JSON-RPC (`/web/session/authenticate`), sin navegador, y guarda la cookie en `sesiones.json` (permisos 600). Las capturas de ese host entran ya dentro, esperan a `.o_action_manager` y, si la cookie caducó, la renuevan solas y repiten. **Solo usuarios de desarrollo** (admin/admin por defecto): el usuario y la clave quedan guardados para renovar.
- La captura controla Chromium por CDP: espera a que la página termine (y a `--elemento <css>` si se pide) y puede sacar la página entera con `--pagina-completa`.
- **Pasos antes de capturar** (`--pasos '<json>'`): `clic`, `clic_texto`, `escribir`, `elegir`, `tecla`, `esperar`, `pausa`, `ir` y `ocultar`, para llegar a lo que ninguna URL abre (un diálogo de error, un formulario). Si algo tapa el elemento, el clic va al elemento mismo. Nada se guarda salvo que un paso lo haga.
- Las sesiones se guardan **por host y base de datos**: todos los Odoo locales usan `localhost:8069` de uno en uno, y se usa la de la base que esté arriba (o `admin/admin` si es nueva).
- **`mod/` — mod de Claude Code (TSX).** Solo dibuja: registra `mostrar_imagen` (una imagen del disco), `capturar_pantalla` (captura y muestra en un paso) e `iniciar_sesion_odoo`, llama al binario y pinta el resultado con `Image`; si hay versión anterior, antes y después lado a lado. Le da a Claude una pista para mostrar su trabajo al validar, solo en kitty o Ghostty. La imagen no llega al modelo: no gasta tokens.

## Requisitos

kitty o Ghostty, Claude Code 2.1.286 o posterior, Rust (`rustup`) y Chromium para las capturas.

## Instalar y probar

```sh
cargo install --path .          # deja ~/.cargo/bin/vitrina, la ruta que usa el mod
cargo test                      # pruebas del binario
claude plugin test mod          # pruebas del dibujo
claude --plugin-dir mod         # una sesión con el mod cargado (en kitty)
```

Comandos del binario: `vitrina preparar <ruta> [--titulo T] [--anterior ID]`, `vitrina capturar <url|host|archivo.html> [--dispositivo escritorio|movil] [--elemento CSS] [--pagina-completa] [--esperar MS]`, `vitrina login <url> [--db D] [--usuario U] [--clave C]` y `vitrina historial [-n 20]`. `VITRINA_DIR` cambia la carpeta del historial.
