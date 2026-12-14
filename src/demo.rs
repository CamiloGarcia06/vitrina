//! `vitrina demo`: un video corto que explica cómo funciona algo, a partir de
//! un guion JSON. Cada escena es una captura real con un título arriba.

use crate::historial::Historial;
use crate::pasos::Paso;
use image::{RgbaImage, imageops};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const ANCHO: u32 = 1280;
const ALTO: u32 = 800;
const FRANJA: u32 = 80;
const FUNDIDO: f64 = 0.4;
/// Lo que el visor del chat muestra sin partir el video.
const TOTAL_MAX: f64 = 60.0;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Guion {
    /// Lo que va delante de cada `pagina`: `localhost:8169`.
    pub base: String,
    #[serde(default = "segundos")]
    segundos: f64,
    /// Lo que se esconde en todas las escenas (selectores CSS).
    #[serde(default)]
    ocultar: Vec<String>,
    escenas: Vec<Escena>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Escena {
    texto: String,
    pagina: String,
    /// Con qué usuario de Odoo se entra; sin él, el de la escena anterior.
    pub usuario: Option<String>,
    pub clave: Option<String>,
    #[serde(default)]
    pasos: Vec<Paso>,
    segundos: Option<f64>,
}

fn segundos() -> f64 {
    3.5
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum Hecha {
    /// Se pidió parar antes del final: quedan las capturas para seguir después.
    Parcial {
        capturadas: usize,
        de: usize,
    },
    Completa(Terminada),
}

#[derive(Serialize)]
pub struct Terminada {
    video: PathBuf,
    segundos: f64,
    /// Todas las escenas en una sola imagen, para revisarlas de un vistazo.
    hoja: PathBuf,
}

/// Lo que hace falta de fuera: capturar una página y dibujar los títulos.
pub trait Camara {
    fn entrar(&self, base: &str, usuario: &str, clave: Option<&str>) -> Result<(), String>;
    fn capturar(&self, url: &str, pasos: &[Paso], destino: &Path) -> Result<(), String>;
    fn dibujar_html(&self, html: &Path, destino: &Path) -> Result<(), String>;
}

pub fn leer(ruta: &Path) -> Result<Guion, String> {
    let texto = std::fs::read_to_string(ruta)
        .map_err(|e| format!("no pude leer {}: {e}", ruta.display()))?;
    let guion: Guion =
        serde_json::from_str(&texto).map_err(|e| format!("el guion no es válido: {e}"))?;
    if guion.escenas.is_empty() {
        return Err("el guion no tiene escenas".into());
    }
    let cortas = guion.duraciones().iter().any(|d| !(1.0..=20.0).contains(d));
    if cortas {
        return Err("cada escena dura entre 1 y 20 segundos".into());
    }
    let total = guion.total();
    if total > TOTAL_MAX {
        return Err(format!(
            "el video duraría {total:.0} s y el chat muestra {TOTAL_MAX} como máximo: quita escenas"
        ));
    }
    Ok(guion)
}

impl Guion {
    fn duraciones(&self) -> Vec<f64> {
        let una = |e: &Escena| e.segundos.unwrap_or(self.segundos);
        self.escenas.iter().map(una).collect()
    }

    fn total(&self) -> f64 {
        let suma: f64 = self.duraciones().iter().sum();
        suma - FUNDIDO * (self.escenas.len() - 1) as f64
    }
}

/// `desde` (la primera es 1) reutiliza las capturas de las escenas anteriores:
/// así, al corregir una, no se repiten los cambios que ya hicieron las otras.
/// `hasta` para ahí sin armar el video: sirve para grabar el resto en otro
/// servidor (el antes con el código viejo, el después con el nuevo).
pub fn grabar(
    historial: &Historial,
    ruta: &Path,
    salida: &Path,
    desde: usize,
    hasta: Option<usize>,
    camara: &impl Camara,
) -> Result<Hecha, String> {
    let guion = leer(ruta)?;
    let n = guion.escenas.len();
    if desde == 0 || desde > n {
        return Err(format!("--desde va de 1 a {n}"));
    }
    let hasta = hasta.unwrap_or(n);
    if hasta < desde || hasta > n {
        return Err(format!("--hasta va de {desde} a {n}"));
    }
    let completa = ruta.canonicalize().map_err(|e| e.to_string())?;
    let nombre = crate::capturar::nombre_de(&completa.display().to_string());
    let carpeta = historial.dir().join("demos").join(nombre);
    std::fs::create_dir_all(&carpeta).map_err(|e| e.to_string())?;
    let captura = |i: usize| carpeta.join(format!("captura-{i:02}.png"));

    for (i, escena) in guion.escenas.iter().enumerate().take(hasta) {
        let numero = i + 1;
        let con_error = |e: String| {
            format!(
                "escena {numero} («{}»): {e}. Corrige el guion y sigue con --desde {numero}",
                escena.texto
            )
        };
        if numero < desde {
            if !captura(numero).is_file() {
                return Err(format!(
                    "falta la captura de la escena {numero}: usa --desde {numero}"
                ));
            }
            continue;
        }
        // Al retomar, se entra con el último usuario pedido antes.
        let anteriores = &guion.escenas[..=i];
        let pedido = if numero == desde {
            anteriores.iter().rev().find(|e| e.usuario.is_some())
        } else {
            Some(escena).filter(|e| e.usuario.is_some())
        };
        if let Some(e) = pedido {
            let usuario = e.usuario.as_deref().unwrap_or_default();
            camara
                .entrar(&guion.base, usuario, e.clave.as_deref())
                .map_err(con_error)?;
        }
        let url = unir(&guion.base, &escena.pagina);
        let ocultar = || guion.ocultar.iter().cloned().map(Paso::Ocultar);
        // Antes, para que no estorbe a los pasos; después, por si volvió a salir.
        let pasos: Vec<Paso> = ocultar()
            .chain(escena.pasos.iter().cloned())
            .chain(ocultar())
            .collect();
        camara
            .capturar(&url, &pasos, &captura(numero))
            .map_err(con_error)?;
    }

    if hasta < n {
        return Ok(Hecha::Parcial {
            capturadas: hasta,
            de: n,
        });
    }

    let titulos = carpeta.join("titulos.png");
    dibujar_titulos(&guion, &carpeta, &titulos, camara)?;
    let cuadros = componer(n, &captura, &titulos, &carpeta)?;
    let hoja = carpeta.join("hoja.png");
    hoja_de(&cuadros, &hoja)?;
    codificar(&cuadros, &guion.duraciones(), salida)?;
    Ok(Hecha::Completa(Terminada {
        video: salida.canonicalize().map_err(|e| e.to_string())?,
        segundos: (guion.total() * 10.0).round() / 10.0,
        hoja,
    }))
}

fn unir(base: &str, pagina: &str) -> String {
    format!(
        "{}/{}",
        base.trim_end_matches('/'),
        pagina.trim_start_matches('/')
    )
}

fn escapar(texto: &str) -> String {
    texto
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Los títulos los dibuja Chromium: no dependen de las fuentes que tenga ffmpeg.
fn dibujar_titulos(
    guion: &Guion,
    carpeta: &Path,
    destino: &Path,
    camara: &impl Camara,
) -> Result<(), String> {
    let filas: String = guion
        .escenas
        .iter()
        .enumerate()
        .map(|(i, e)| format!("<div><span>{}. {}</span></div>", i + 1, escapar(&e.texto)))
        .collect();
    let html = format!(
        "<!doctype html><meta charset=\"utf-8\"><style>*{{margin:0}}html{{background:#111827}}\
         ::-webkit-scrollbar{{display:none}}\
         div{{box-sizing:border-box;width:{ANCHO}px;height:{FRANJA}px;padding:0 32px;display:flex;\
         align-items:center;overflow:hidden;color:#fff;font:700 30px/1.1 sans-serif}}</style>{filas}\
         <script>document.querySelectorAll('span').forEach(s=>{{let t=30;\
         while(s.scrollHeight>{FRANJA}-8&&t>14)s.style.fontSize=--t+'px'}})</script>"
    );
    let ruta = carpeta.join("titulos.html");
    std::fs::write(&ruta, html).map_err(|e| e.to_string())?;
    camara.dibujar_html(&ruta, destino)
}

fn componer(
    n: usize,
    captura: &impl Fn(usize) -> PathBuf,
    titulos: &Path,
    carpeta: &Path,
) -> Result<Vec<PathBuf>, String> {
    let abrir = |r: &Path| {
        image::open(r)
            .map(|i| i.to_rgba8())
            .map_err(|e| e.to_string())
    };
    let titulos = abrir(titulos)?;
    (1..=n)
        .map(|i| {
            let mut lienzo = RgbaImage::from_pixel(ANCHO, ALTO + FRANJA, [17, 24, 39, 255].into());
            let y = FRANJA * (i as u32 - 1);
            let titulo = imageops::crop_imm(&titulos, 0, y, ANCHO, FRANJA).to_image();
            imageops::replace(&mut lienzo, &titulo, 0, 0);
            imageops::replace(&mut lienzo, &abrir(&captura(i))?, 0, i64::from(FRANJA));
            let ruta = carpeta.join(format!("cuadro-{i:02}.png"));
            lienzo.save(&ruta).map_err(|e| e.to_string())?;
            Ok(ruta)
        })
        .collect()
}

/// Dos columnas a un tamaño en el que todavía se leen los textos.
fn hoja_de(cuadros: &[PathBuf], destino: &Path) -> Result<(), String> {
    let (ancho, alto) = (640, (ALTO + FRANJA) / 2);
    let filas = cuadros.len().div_ceil(2) as u32;
    let mut hoja = RgbaImage::from_pixel(ancho * 2, alto * filas, [0, 0, 0, 255].into());
    for (i, ruta) in cuadros.iter().enumerate() {
        let cuadro = image::open(ruta).map_err(|e| e.to_string())?.to_rgba8();
        let chico = imageops::resize(&cuadro, ancho, alto, imageops::FilterType::Triangle);
        let (x, y) = (i as u32 % 2 * ancho, i as u32 / 2 * alto);
        imageops::replace(&mut hoja, &chico, i64::from(x), i64::from(y));
    }
    hoja.save(destino).map_err(|e| e.to_string())
}

fn codificar(cuadros: &[PathBuf], duraciones: &[f64], salida: &Path) -> Result<(), String> {
    if let Some(padre) = salida.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(padre).map_err(|e| e.to_string())?;
    }
    let mut orden = Command::new("ffmpeg");
    orden.args(["-nostdin", "-v", "error", "-y"]);
    for (cuadro, d) in cuadros.iter().zip(duraciones) {
        orden
            .args(["-loop", "1", "-framerate", "25", "-t", &d.to_string(), "-i"])
            .arg(cuadro);
    }
    orden
        .args(["-filter_complex", &filtro(duraciones), "-map", "[fin]"])
        .args(["-c:v", "libx264", "-crf", "20", "-movflags", "+faststart"])
        .arg(salida)
        .stdin(Stdio::null());
    let hecho = orden.output().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => "no encuentro ffmpeg".to_string(),
        _ => e.to_string(),
    })?;
    if hecho.status.success() {
        return Ok(());
    }
    Err(String::from_utf8_lossy(&hecho.stderr).trim().to_string())
}

/// Cada escena entra con un fundido sobre la anterior.
fn filtro(duraciones: &[f64]) -> String {
    let mut f = String::new();
    let mut previo = "0:v".to_string();
    let mut inicio = 0.0;
    for i in 1..duraciones.len() {
        inicio += duraciones[i - 1] - FUNDIDO;
        f.push_str(&format!(
            "[{previo}][{i}:v]xfade=transition=fade:duration={FUNDIDO}:offset={inicio:.3}[x{i}];"
        ));
        previo = format!("x{i}");
    }
    f + &format!("[{previo}]format=yuv420p[fin]")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guion(json: &str) -> Result<Guion, String> {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join("g.json");
        std::fs::write(&ruta, json).unwrap();
        leer(&ruta)
    }

    #[test]
    fn la_duracion_descuenta_los_fundidos() {
        let g = guion(
            r#"{"base":"x","segundos":3,"escenas":[
                {"texto":"a","pagina":"/"},{"texto":"b","pagina":"/","segundos":5}]}"#,
        )
        .unwrap();
        assert!((g.total() - 7.6).abs() < 1e-9);
        assert!(filtro(&g.duraciones()).contains("offset=2.600"));
    }

    #[test]
    fn rechaza_un_video_que_el_chat_no_muestra_entero() {
        let escena = r#"{"texto":"a","pagina":"/","segundos":20}"#;
        let json = format!(r#"{{"base":"x","escenas":[{}]}}"#, [escena; 4].join(","));
        assert!(guion(&json).err().unwrap().contains("60"));
    }

    #[test]
    fn una_sola_escena_no_lleva_fundido() {
        assert_eq!(filtro(&[3.0]), "[0:v]format=yuv420p[fin]");
    }

    #[test]
    fn el_texto_del_titulo_no_se_interpreta_como_html() {
        assert_eq!(escapar("<b> & x"), "&lt;b&gt; &amp; x");
    }
}
