---
name: video-demo
description: Genera de cero un video corto que demuestra cómo funciona una funcionalidad nueva o un arreglo (feat, fix, ticket) en una app web (Odoo u otra) y lo enseña en el chat. Úsala cuando pidan un video, una demo o una grabación de un ticket, una historia de usuario, un bug corregido, un permiso, un botón o un flujo; también "muéstrame cómo funciona el ticket X" o "hazme un video del ticket X".
---

# Video de demostración

Cada escena es una captura real con un título arriba; `vitrina demo` captura, rotula y arma el MP4.
Se graba siempre de cero: no reutilices un video ni un guion que ya exista, aunque sea del mismo ticket.
No escribas scripts de Playwright, Selenium o ffmpeg, ni copies bases a mano: los comandos ya lo hacen.
Si `vitrina` no está en el PATH, usa `~/.cargo/bin/vitrina`.

Objetivo: menos de 5 minutos y entre 4 y 8 escenas (unos 15 a 28 segundos).

## 1. Entiende el cambio

Lee lo mínimo: los commits del ticket (`git log --all --grep=<número>`), las vistas y los modelos que tocó.
Anota el `name` de los botones y campos nuevos: serán los selectores.

La demo tiene que probar el comportamiento, no enseñar pantallas: alguien hace la acción y se ve el resultado en el sistema. Elige UNA historia:

- **Feat:** quién lo necesita, la acción con lo nuevo y el resultado. Si la novedad impide algo, muestra el bloqueo y luego el camino que sí funciona.
- **Fix:** la misma acción dos veces, con los mismos datos. Antes: se ve el error (recuadro rojo). Después: se ve bien (recuadro verde). Mira la sección 5.

Si la persona pidió mostrar algo concreto, esa es la historia.

### Comprueba que el código del ticket es el que corre

`docker inspect <contenedor-odoo> --format '{{range .Mounts}}{{.Source}} -> {{.Destination}}{{println}}{{end}}'` dice qué carpeta usa. Los commits del ticket tienen que estar ahí: `git -C <carpeta> merge-base --is-ancestor <commit> HEAD`.
Si no están, saca el código a una carpeta temporal, sin cambiar de rama ni crear worktrees en el repo de la persona:

```sh
mkdir -p <tmp>/codigo && git archive <rama o commit> <carpeta de módulos> | tar -x -C <tmp>/codigo
```

y úsala con `--montar`. Compara la `version` del `__manifest__.py` con la de la base (`SELECT latest_version FROM ir_module_module WHERE name = '...'`): si es distinta, o si el cambio toca XML o campos, agrega `--actualizar <módulo>`.

## 2. Copia el Odoo (solo si la app es Odoo en Docker)

La demo guarda cambios de verdad: nunca la grabes sobre la base de trabajo.

```sh
docker ps -a --format '{{.Names}}\t{{.Image}}\t{{.Status}}'
vitrina copia subir --web <contenedor-odoo> --base <base>
```

- Puede estar apagado. La respuesta trae la URL, y los usuarios como `login (Nombre)`: todos entran con la clave `admin`.
- Si el código del ticket no es el que está montado: `--montar <carpeta>:<destino del montaje>` (y `--actualizar <módulo>` si hace falta).
- Si dice que ya hay una copia, puede ser de otra sesión de la persona: pregúntale antes de bajarla.
- El correo y las tareas programadas quedan apagados, pero un botón que llame a un servicio externo lo llamará de verdad: no lo pulses.
- Para buscar un registro de ejemplo: `docker exec <contenedor-postgres> psql -U <usuario> -d vitrina_copia -Atc "..."`.
- Prefiere registros y usuarios de prueba: en el video no deberían verse clientes, personas ni precios reales.
- Prepara datos solo en `vitrina_copia`.

Si la app no es Odoo, usa su entorno local y avisa antes si la demo va a guardar cambios en él.

## 3. Escribe el guion

En la carpeta temporal de la sesión, `guion.json`:

```json
{
  "base": "localhost:8169",
  "ocultar": [".database_expiration_panel"],
  "escenas": [
    {"texto": "La orden está sin bloquear", "usuario": "admin", "pagina": "/odoo/sales/12",
     "pasos": [{"resaltar": "button[name=action_lock]"}]},
    {"texto": "El cambio no se permite", "pagina": "/odoo/sales/12",
     "pasos": [{"clic": "button[name=action_x]"}, {"esperar": ".modal"},
               {"resaltar": {"en": ".modal .modal-body", "color": "rojo"}}]}
  ]
}
```

- Cada escena abre su página desde cero; lo que un paso guarda sí queda para las siguientes. Un diálogo que sigue abierto entre escenas hay que volver a abrirlo.
- Pasos: `clic`, `clic_texto`, `escribir` {en, texto}, `elegir` {en, valor}, `tecla`, `esperar`, `pausa` (ms), `ir`, `ocultar`, `resaltar`.
- `resaltar` recuadra el elemento donde esté: nunca calcules coordenadas. Azul para señalar, rojo para un bloqueo, verde para el resultado.
- `usuario` cambia de sesión y se mantiene hasta que otra escena lo cambie.
- Títulos: una frase corta en el idioma de la persona, sin numerar (el número se pone solo).

### Odoo

- El aviso de licencia vencida tapa la pantalla, pero no impide usarla: basta con `ocultar` `.database_expiration_panel`. No montes otra base por eso.
- Registro directo: `/odoo/action-<módulo>.<acción>/<id>`. Usuarios: `/odoo/action-base.action_res_users/<id>`.
- Los permisos técnicos solo aparecen con `?debug=1`. Cada casilla es `div[name=in_group_<id del grupo>]`, y se marca con un clic en su `input`.
- Guardar: `{"clic": ".o_form_button_save"}` y una `pausa` de 1200.
- En un campo con búsqueda (many2one), no escribas: haz clic en el `input`, `pausa` de 1500 y `clic_texto` con la opción. Si no sale entre las primeras, cambia la `sequence` en la copia.

## 4. Graba y revisa

```sh
vitrina demo guion.json --salida ~/Videos/<ticket>-<tema>.mp4
```

- Tarda unos 5 segundos por escena: con más de 15 escenas o pasos lentos, sube el límite de tiempo del comando.
- Si una escena falla, el error dice cuál y por qué. Corrígela y sigue con `--desde <n>`: no repite lo que ya guardaron las anteriores.
- Mira UNA vez la imagen `hoja` que devuelve: trae todas las escenas. Comprueba que cada título sea cierto y que el recuadro esté donde debe. No abras las capturas una por una.

## 5. Si es un fix: el antes y el después

Un solo guion, con las escenas del antes primero, grabado en dos copias:

1. **Código sin el arreglo.** Parte del código actual y quita solo los commits del fix; así sigue siendo compatible con la base:
   ```sh
   mkdir -p <tmp>/sin-fix && git archive <commit con el fix> <carpeta de módulos> | tar -x -C <tmp>/sin-fix
   git diff <commit anterior al fix> <commit del fix> -- <carpeta de módulos> > <tmp>/fix.patch
   cd <tmp>/sin-fix && patch -R -p1 < <tmp>/fix.patch
   ```
   Los tests y traducciones que no encajen no importan; el código sí. Si el fix cambió XML, agrega `--actualizar <módulo>`.
2. `vitrina copia subir ... --montar <tmp>/sin-fix/<carpeta de módulos>:<destino>` y `vitrina demo guion.json --salida X.mp4 --hasta <última del antes>`.
3. `vitrina copia bajar`, `vitrina copia subir` con el código arreglado y `vitrina demo guion.json --salida X.mp4 --desde <primera del después>`. Arma el video completo.

Las dos copias parten de la misma base, así que los mismos registros sirven para ambas; los datos que prepares hay que ponerlos en las dos. La primera escena de cada parte lleva `usuario`.
Títulos: «Antes: …» y «Ahora: …».
Comprueba que el error de verdad aparece en el antes. Si no logras reproducirlo, dilo y no lo simules.

## 6. Muestra y limpia

1. `mostrar_video` con el MP4. Pasa `duracion` si dura más de 30 segundos.
2. `vitrina copia bajar`, siempre, también si algo falló. Solo si la copia la subiste tú.
3. Borra el código temporal que sacaste.
4. En la respuesta: qué muestra el video, la ruta del archivo, que son capturas unidas y no una grabación continua, y si se ven nombres o datos reales, para que lo revisen antes de compartirlo.
