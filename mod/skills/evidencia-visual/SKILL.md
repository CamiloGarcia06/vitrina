---
name: evidencia-visual
description: Enseña en el chat las imágenes de un cambio recortadas a la zona que importa, con un recuadro y una etiqueta corta. Úsala siempre que haya que mostrar capturas de un cambio o de la evidencia de un ticket, build, fix o verificación (también las que dejó nybo en `evidence/` o nybo-ui-evidence), y cuando pidan "muéstrame las imágenes", "las capturas", "la evidencia", "el antes y el después" o "cómo quedó". Para un video usa video-demo.
---

# Evidencia visual de un cambio

La persona tiene que entender cada imagen en dos segundos: qué mirar y qué demuestra.
Nunca enseñes una pantalla entera sin señalar nada.

## 1. Elige pocas

Una imagen por cosa que se demuestra, entre 2 y 5. Ordénalas como una historia: el antes, la acción, el resultado y el caso límite si lo hay.
Si hay más archivos, muestra las que prueban el cambio y di cuántas quedaron fuera y en qué carpeta.

## 2. Consigue cada imagen

**Ya hay capturas** (la carpeta `evidence/` del plan, `/tmp/nybo-ui-evidence/`, una ruta que dio la persona): úsalas, no las repitas.

1. Ábrela con Read. Comprueba que muestra lo que dice su nombre.
2. Mide el elemento en píxeles de la imagen original. Si Read avisa que la redujo, corrige la escala.
3. `mostrar_imagen`:

```json
{"ruta": "/ruta/01.png", "titulo": "Antes: se podía crear otra entrega",
 "marcas": [{"x": 300, "y": 113, "ancho": 108, "alto": 33, "color": "rojo", "texto": "Seguía disponible"}]}
```

Si junto a la captura hay un `.marcas.json` (sección 4), usa esas medidas en vez de calcularlas.

**No hay capturas y la app está arriba**: `capturar_pantalla` con `resaltar` como último paso. Ahí no se calcula nada, la posición sale de la página:

```json
{"destino": "localhost:8069/odoo/sales/12", "titulo": "Ahora: el botón ya no está",
 "pasos": [{"resaltar": {"en": ".o_statusbar_buttons", "color": "verde", "texto": "Ya no aparece"}}]}
```

Los pasos hacen clics de verdad. Si para llegar al estado hay que guardar o confirmar algo, avisa antes o usa una copia (`vitrina copia`, explicada en la skill video-demo).

## 3. Señala bien

- **Color:** rojo para el error o el comportamiento viejo, verde para el resultado correcto, azul para ubicar algo.
- **Etiqueta:** de 2 a 5 palabras, en el idioma de la persona. Dice qué pasa, no qué es: «Ya no aparece», «Sale el aviso», «Quedan 3 por entregar».
- **Título:** lo que la imagen demuestra. En un arreglo empieza por «Antes:» o «Ahora:».
- **Una o dos marcas por imagen**, cerca una de otra: si están lejos, el recorte crece y pierde sentido. Mejor dos imágenes.
- **Algo que desapareció:** marca la barra o la fila donde estaba, no el elemento que quedó en su lugar.
- **Antes y después de lo mismo:** muestra primero el antes y pasa su id en `anterior` al mostrar el después; salen juntos.
- `completa: true` solo si la persona pide la imagen entera o si lo que importa es toda la pantalla.

Con `mostrar_imagen` la posición es a ojo: la respuesta trae la ruta del resultado. Ábrela con Read y, si el recuadro no cae en su sitio, corrígelo y muéstrala otra vez.

## 4. Si vas a tomar la evidencia tú

Sigue el proceso del proyecto (en nybo, nybo-ui-evidence decide dónde y cómo se guarda) y enseña el resultado con esta skill.
Si escribes el script de captura, guarda al lado de cada imagen las medidas de lo que importa, en píxeles de la imagen; así el recuadro queda exacto:

```js
const caja = await page.locator('button[name=action_x]').boundingBox()  // multiplica por deviceScaleFactor si no es 1
// 01-boton-visible.png → 01-boton-visible.marcas.json
// [{"x": caja.x, "y": caja.y, "ancho": caja.width, "alto": caja.height, "color": "rojo", "texto": "..."}]
```

Con página completa, suma el desplazamiento de la página a `y`.

Lo que muestra un subagente no llega al chat: pídele las rutas de las capturas y enséñalas tú desde la conversación principal.

## 5. Cierra

- No modifiques ni reemplaces los archivos de evidencia: las marcas van en una copia, cuya ruta trae la respuesta. Guárdala junto a la evidencia solo si la persona lo pide.
- En la respuesta, una línea por imagen con lo que demuestra. No repitas lo que ya dice la etiqueta.
- Si una captura no prueba lo que debería, dilo y no la presentes como evidencia.
- Avisa si se ven nombres, precios o datos reales, por si la persona va a compartirla.
