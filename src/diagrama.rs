//! Diagramas Mermaid a PNG, con el mismo Chromium sin ventana de las capturas.
//!
//! Mermaid va dentro del binario: no hace falta internet y el diagrama no sale
//! del equipo. La imagen se guarda en una ruta fija por archivo (o por título),
//! así que dibujar otra vez el mismo diagrama enlaza con la versión anterior.

use crate::capturar::{self, Error};
use headless_chrome::protocol::cdp::Page;
use serde::Deserialize;
use serde_json::json;
use std::path::{Path, PathBuf};

const MERMAID: &str = include_str!("../assets/mermaid/mermaid.min.js");
const PAGINA: &str = "<!doctype html><meta charset=\"utf-8\">\
    <style>body{margin:0}#lienzo{display:inline-block;padding:24px}#lienzo svg{display:block}#lienzo svg *{filter:none!important}</style>\
    <div id=\"lienzo\"></div><script src=\"mermaid.min.js\"></script>";
/// Píxeles por píxel CSS, para que el texto se lea nítido.
const ESCALA: f64 = 2.0;
/// Un diagrama más grande que esto (en píxeles finales) se dibuja a menos escala.
const LADO_MAX: f64 = 8000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Tema {
    Oscuro,
    Claro,
}

impl Tema {
    /// El tema de Mermaid y el color de fondo.
    fn colores(self) -> (&'static str, &'static str) {
        match self {
            Tema::Oscuro => ("dark", "#1b1b1f"),
            Tema::Claro => ("default", "#ffffff"),
        }
    }
}

/// El código de un archivo: el de un `.mmd` tal cual, o el de un bloque
/// ```` ```mermaid ```` de un Markdown (`bloque` empieza en 1).
pub fn codigo_de(texto: &str, bloque: Option<usize>) -> Result<String, String> {
    let bloques = bloques(texto);
    match (bloques.as_slice(), bloque) {
        ([], None) => Ok(texto.to_string()),
        ([], Some(_)) => Err("no hay bloques ```mermaid en el texto".into()),
        ([uno], None) => Ok(uno.clone()),
        (varios, None) => Err(format!(
            "hay {} diagramas; indica cuál con --bloque (de 1 a {})",
            varios.len(),
            varios.len()
        )),
        (todos, Some(n)) => n
            .checked_sub(1)
            .and_then(|i| todos.get(i))
            .cloned()
            .ok_or_else(|| format!("no existe el bloque {n}: hay {}", todos.len())),
    }
}

fn bloques(texto: &str) -> Vec<String> {
    let mut bloques = Vec::new();
    let mut lineas = texto.lines();
    while let Some(linea) = lineas.next() {
        let inicio = linea.trim_start();
        let cerca: String = inicio.chars().take_while(|c| *c == '`').collect();
        if cerca.len() < 3 {
            continue;
        }
        let es_mermaid = inicio[cerca.len()..].trim() == "mermaid";
        // Se consume hasta el cierre también en los bloques de otros lenguajes.
        let cuerpo: Vec<&str> = lineas
            .by_ref()
            .take_while(|l| !(l.trim().starts_with(&cerca) && l.trim().chars().all(|c| c == '`')))
            .collect();
        if es_mermaid {
            bloques.push(cuerpo.join("\n"));
        }
    }
    bloques
}

/// La ruta fija del diagrama que se identifica con `clave`.
pub fn ruta_de(carpeta: &Path, clave: &str) -> PathBuf {
    carpeta
        .join("diagramas")
        .join(format!("{}.png", capturar::nombre_de(clave)))
}

#[derive(Deserialize)]
struct Dibujo {
    ancho: f64,
    alto: f64,
    error: Option<String>,
}

/// Dibuja `codigo` y guarda el PNG en `destino`.
pub fn dibujar(codigo: &str, tema: Tema, destino: &Path) -> Result<(), Error> {
    if codigo.trim().is_empty() {
        return Err(Error::Diagrama("está vacío".into()));
    }
    let carpeta = tempfile::tempdir()?;
    std::fs::write(carpeta.path().join("mermaid.min.js"), MERMAID)?;
    let pagina = carpeta.path().join("index.html");
    std::fs::write(&pagina, PAGINA)?;

    let perfil = tempfile::tempdir()?;
    let navegador = capturar::abrir(perfil.path(), (1280, 800))?;
    let tab = navegador.new_tab().map_err(capturar::fallo)?;
    tab.set_default_timeout(capturar::LIMITE);
    tab.navigate_to(&format!("file://{}", pagina.display()))
        .and_then(|t| t.wait_until_navigated())
        .map_err(capturar::fallo)?;

    let (nombre, fondo) = tema.colores();
    let datos = json!({ "codigo": codigo, "tema": nombre, "fondo": fondo });
    // El SVG de Mermaid se adapta al ancho de la página: se le fija su tamaño real.
    let js = format!(
        "(async () => {{
            const d = {datos};
            try {{
                document.body.style.background = d.fondo;
                mermaid.initialize({{ startOnLoad: false, securityLevel: 'strict', theme: d.tema }});
                const {{ svg }} = await mermaid.render('diagrama', d.codigo);
                const lienzo = document.getElementById('lienzo');
                lienzo.innerHTML = svg;
                const el = lienzo.querySelector('svg');
                const caja = el.viewBox.baseVal;
                if (caja && caja.width) {{
                    el.style.maxWidth = 'none';
                    el.setAttribute('width', caja.width);
                    el.setAttribute('height', caja.height);
                }}
                await document.fonts.ready;
                const r = lienzo.getBoundingClientRect();
                return JSON.stringify({{ ancho: Math.ceil(r.width), alto: Math.ceil(r.height) }});
            }} catch (e) {{
                return JSON.stringify({{ ancho: 0, alto: 0, error: String(e?.message ?? e) }});
            }}
        }})()"
    );
    let respuesta = tab.evaluate(&js, true).map_err(capturar::fallo)?;
    let dibujo: Dibujo = respuesta
        .value
        .as_ref()
        .and_then(|v| v.as_str())
        .and_then(|t| serde_json::from_str(t).ok())
        .ok_or_else(|| Error::Diagrama("Mermaid no respondió".into()))?;
    if let Some(error) = dibujo.error {
        return Err(Error::Diagrama(error));
    }

    capturar::guardar_recorte(
        &tab,
        Page::Viewport {
            x: 0.0,
            y: 0.0,
            width: dibujo.ancho.max(1.0),
            height: dibujo.alto.max(1.0),
            scale: ESCALA.min(LADO_MAX / dibujo.ancho.max(dibujo.alto).max(1.0)),
        },
        destino,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const MD: &str = "# Plan\n```sh\necho '```mermaid'\n```\n```mermaid\nflowchart LR\n  A-->B\n```\ntexto\n  ```mermaid\n  pie\n  ```\n";

    #[test]
    fn el_codigo_suelto_se_usa_tal_cual() {
        assert_eq!(
            codigo_de("flowchart LR\n A-->B", None).unwrap(),
            "flowchart LR\n A-->B"
        );
    }

    #[test]
    fn de_un_markdown_se_elige_el_bloque() {
        assert_eq!(codigo_de(MD, Some(1)).unwrap(), "flowchart LR\n  A-->B");
        assert_eq!(codigo_de(MD, Some(2)).unwrap().trim(), "pie");
        assert!(codigo_de(MD, None).unwrap_err().contains("hay 2 diagramas"));
        assert!(codigo_de(MD, Some(0)).is_err());
        assert!(codigo_de(MD, Some(3)).is_err());
    }

    #[test]
    fn con_un_solo_bloque_no_hace_falta_decir_cual() {
        assert_eq!(codigo_de("```mermaid\npie\n```", None).unwrap(), "pie");
    }

    #[test]
    fn la_ruta_depende_de_la_clave() {
        let c = Path::new("/h");
        assert_eq!(ruta_de(c, "Login"), ruta_de(c, "Login"));
        assert_ne!(ruta_de(c, "Login"), ruta_de(c, "Pago"));
    }
}
