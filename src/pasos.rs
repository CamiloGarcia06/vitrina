//! Pasos antes de capturar: clics, texto, teclas y esperas, para llegar a un
//! estado que ninguna URL abre (un diálogo de error, un formulario a medias).
//!
//! Se escriben en JSON, uno por objeto:
//! `[{"clic_texto": "Nuevo"}, {"escribir": {"en": "input#name", "texto": "Hola"}},
//!   {"tecla": "Enter"}, {"esperar": ".o_dialog"}]`

use headless_chrome::Tab;
use serde::Deserialize;
use std::time::{Duration, Instant};

const ESPERA_ELEMENTO: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Paso {
    /// Ir a otra URL (misma sesión).
    Ir(String),
    /// Clic en el primer elemento visible que cumple el selector CSS.
    Clic(String),
    /// Clic en el botón, enlace o pestaña visible cuyo texto es este (sin
    /// distinguir mayúsculas). Lo más cómodo en Odoo: `{"clic_texto": "Guardar"}`.
    ClicTexto(String),
    /// Escribe en un campo (lo enfoca y teclea, como una persona).
    Escribir { en: String, texto: String },
    /// Elige una opción de un `<select>` por su valor o su texto.
    Elegir { en: String, valor: String },
    /// Pulsa una tecla: Enter, Tab, Escape, ArrowDown...
    Tecla(String),
    /// Espera a que aparezca un elemento.
    Esperar(String),
    /// Pausa fija, en milisegundos.
    Pausa(u64),
    /// Esconde lo que estorba en la captura (un aviso, un banner).
    Ocultar(String),
    /// Dibuja un recuadro alrededor de un elemento, para señalarlo.
    Resaltar(Resalte),
}

/// `{"resaltar": "css"}` o `{"resaltar": {"en": "css", "color": "verde"}}`.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum Resalte {
    Simple(String),
    ConColor { en: String, color: Color },
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Color {
    Azul,
    Verde,
    Rojo,
}

impl Resalte {
    fn partes(&self) -> (&str, Color) {
        match self {
            Resalte::Simple(en) => (en, Color::Azul),
            Resalte::ConColor { en, color } => (en, *color),
        }
    }
}

impl Color {
    fn css(self) -> &'static str {
        match self {
            Color::Azul => "#3b82f6",
            Color::Verde => "#22c55e",
            Color::Rojo => "#ef4444",
        }
    }
}

impl Paso {
    fn describir(&self) -> String {
        match self {
            Paso::Ir(u) => format!("ir a {u}"),
            Paso::Clic(s) => format!("clic en «{s}»"),
            Paso::ClicTexto(t) => format!("clic en el texto «{t}»"),
            Paso::Escribir { en, .. } => format!("escribir en «{en}»"),
            Paso::Elegir { en, valor } => format!("elegir «{valor}» en «{en}»"),
            Paso::Tecla(t) => format!("tecla {t}"),
            Paso::Esperar(s) => format!("esperar «{s}»"),
            Paso::Pausa(ms) => format!("pausa de {ms} ms"),
            Paso::Ocultar(s) => format!("ocultar «{s}»"),
            Paso::Resaltar(r) => format!("resaltar «{}»", r.partes().0),
        }
    }
}

pub fn leer(json: &str) -> Result<Vec<Paso>, String> {
    serde_json::from_str(json).map_err(|e| format!("los pasos no son válidos: {e}"))
}

/// Ejecuta los pasos en orden; el error dice cuál falló y por qué.
pub fn ejecutar(tab: &Tab, pasos: &[Paso], quieta: impl Fn(&Tab)) -> Result<(), String> {
    for (i, paso) in pasos.iter().enumerate() {
        uno(tab, paso).map_err(|e| format!("paso {} ({}): {e}", i + 1, paso.describir()))?;
        quieta(tab);
    }
    Ok(())
}

fn uno(tab: &Tab, paso: &Paso) -> Result<(), String> {
    match paso {
        Paso::Ir(url) => {
            tab.navigate_to(url).map_err(|e| e.to_string())?;
            tab.wait_until_navigated().map_err(|e| e.to_string())?;
        }
        Paso::Clic(selector) => {
            esperar(tab, selector)?;
            clic(tab, selector)?;
        }
        Paso::ClicTexto(texto) => {
            marcar_por_texto(tab, texto)?;
            clic(tab, MARCA_SELECTOR)?;
        }
        Paso::Escribir { en, texto } => {
            esperar(tab, en)?;
            tab.find_element(en)
                .and_then(|el| el.type_into(texto).map(|_| ()))
                .map_err(|e| e.to_string())?;
        }
        Paso::Elegir { en, valor } => {
            esperar(tab, en)?;
            let js = format!(
                "(() => {{ const s = document.querySelector({en}); const v = {valor};
                   const o = [...s.options].find(o => o.value === v || o.text.trim() === v);
                   if (!o) return false; s.value = o.value;
                   s.dispatchEvent(new Event('change', {{ bubbles: true }})); return true; }})()",
                en = serde_json::to_string(en).unwrap_or_default(),
                valor = serde_json::to_string(valor).unwrap_or_default(),
            );
            let hecho = tab
                .evaluate(&js, false)
                .ok()
                .and_then(|r| r.value)
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if !hecho {
                return Err(format!("no hay una opción «{valor}»"));
            }
        }
        Paso::Tecla(tecla) => {
            tab.press_key(tecla).map_err(|e| e.to_string())?;
        }
        Paso::Esperar(selector) => esperar(tab, selector)?,
        Paso::Pausa(ms) => std::thread::sleep(Duration::from_millis(*ms)),
        Paso::Ocultar(selector) => {
            let js = format!(
                "document.querySelectorAll({}).forEach(e => e.style.setProperty('display', 'none', 'important'))",
                serde_json::to_string(selector).unwrap_or_default()
            );
            tab.evaluate(&js, false).map_err(|e| e.to_string())?;
        }
        Paso::Resaltar(resalte) => {
            let (en, color) = resalte.partes();
            esperar(tab, en)?;
            resaltar(tab, en, color)?;
        }
    }
    Ok(())
}

/// Un recuadro fijo encima de la página: no cambia el diseño ni el elemento.
fn resaltar(tab: &Tab, selector: &str, color: Color) -> Result<(), String> {
    let js = format!(
        "(() => {{ const el = [...document.querySelectorAll({sel})].find(e => e.getClientRects().length);
           if (!el) return false;
           const alto = innerHeight, de = el.getBoundingClientRect();
           if (de.top < 0 || de.bottom > alto) el.scrollIntoView({{ block: 'center' }});
           const r = el.getBoundingClientRect(), m = 5, marca = document.createElement('div');
           marca.style.cssText = `position:fixed;z-index:2147483647;pointer-events:none;box-sizing:border-box;
             left:${{r.left - m}}px;top:${{r.top - m}}px;width:${{r.width + 2 * m}}px;height:${{r.height + 2 * m}}px;
             border:4px solid {color};border-radius:6px`;
           document.body.append(marca); return true; }})()",
        sel = serde_json::to_string(selector).unwrap_or_default(),
        color = color.css(),
    );
    let visible = tab
        .evaluate(&js, false)
        .map_err(|e| e.to_string())?
        .value
        .and_then(|v| v.as_bool());
    if visible == Some(true) {
        return Ok(());
    }
    Err("el elemento está en la página, pero no se ve".into())
}

/// Un clic de verdad (ratón por CDP) si el elemento está a la vista y nada lo
/// tapa; si algo lo tapa (un banner, un aviso fijo), el clic se hace sobre el
/// elemento mismo, para no pulsar lo que hay encima.
fn clic(tab: &Tab, selector: &str) -> Result<(), String> {
    let js = format!(
        "(() => {{ const el = document.querySelector({sel}); if (!el) return 'falta';
           el.scrollIntoView({{ block: 'center' }});
           const r = el.getBoundingClientRect();
           const arriba = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
           if (arriba && (el === arriba || el.contains(arriba) || arriba.contains(el))) return 'libre';
           el.click(); return 'tapado'; }})()",
        sel = serde_json::to_string(selector).unwrap_or_default()
    );
    let estado = tab
        .evaluate(&js, false)
        .map_err(|e| e.to_string())?
        .value
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_default();
    match estado.as_str() {
        "libre" => tab
            .find_element(selector)
            .and_then(|el| el.click().map(|_| ()))
            .map_err(|e| e.to_string()),
        "tapado" => Ok(()),
        _ => Err("el elemento desapareció".into()),
    }
}

fn esperar(tab: &Tab, selector: &str) -> Result<(), String> {
    tab.wait_for_element_with_custom_timeout(selector, ESPERA_ELEMENTO)
        .map(|_| ())
        .map_err(|_| format!("no apareció en {} s", ESPERA_ELEMENTO.as_secs()))
}

const MARCA: &str = "data-vitrina-objetivo";
const MARCA_SELECTOR: &str = "[data-vitrina-objetivo]";

/// Busca (hasta 15 s) el elemento clicable visible con ese texto y lo marca
/// con un atributo para que CDP haga un clic de verdad sobre él. Prefiere el
/// texto exacto; si no hay, el que lo contiene.
fn marcar_por_texto(tab: &Tab, texto: &str) -> Result<(), String> {
    let js = format!(
        "(() => {{
          document.querySelectorAll('[{MARCA}]').forEach(e => e.removeAttribute('{MARCA}'));
          const buscado = {texto}.trim().toLowerCase();
          const candidatos = [...document.querySelectorAll(
            'button, a, [role=button], [role=tab], [role=menuitem], [role=option], label, li, .o_menu_item, .dropdown-item, .o_statusbar_status button')]
            .filter(e => e.offsetParent !== null || e.getClientRects().length > 0);
          const textoDe = e => (e.innerText || e.textContent || '').trim().toLowerCase();
          const el = candidatos.find(e => textoDe(e) === buscado)
                  || candidatos.find(e => textoDe(e).includes(buscado));
          if (!el) return false;
          el.scrollIntoView({{ block: 'center' }});
          el.setAttribute('{MARCA}', '1');
          return true;
        }})()",
        texto = serde_json::to_string(texto).unwrap_or_default(),
    );
    let inicio = Instant::now();
    while inicio.elapsed() < ESPERA_ELEMENTO {
        let hallado = tab
            .evaluate(&js, false)
            .ok()
            .and_then(|r| r.value)
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if hallado {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    Err(format!(
        "no hay nada visible con el texto «{texto}» en {} s",
        ESPERA_ELEMENTO.as_secs()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_cada_tipo_de_paso() {
        let pasos = leer(
            r#"[{"ir": "http://x/y"}, {"clic": ".b"}, {"clic_texto": "Guardar"},
                {"escribir": {"en": "input", "texto": "hola"}},
                {"elegir": {"en": "select", "valor": "es_AR"}},
                {"tecla": "Enter"}, {"esperar": ".o_dialog"}, {"pausa": 300},
                {"ocultar": ".database_expiration_panel"},
                {"resaltar": ".a"}, {"resaltar": {"en": ".b", "color": "rojo"}}]"#,
        )
        .unwrap();
        assert_eq!(pasos.len(), 11);
        assert_eq!(
            pasos[10],
            Paso::Resaltar(Resalte::ConColor {
                en: ".b".into(),
                color: Color::Rojo
            })
        );
        assert_eq!(pasos[2], Paso::ClicTexto("Guardar".into()));
        assert_eq!(
            pasos[3],
            Paso::Escribir {
                en: "input".into(),
                texto: "hola".into()
            }
        );
    }

    #[test]
    fn un_paso_desconocido_se_rechaza_con_un_mensaje_claro() {
        let error = leer(r#"[{"pulsar": "x"}]"#).unwrap_err();
        assert!(error.starts_with("los pasos no son válidos"));
    }
}
