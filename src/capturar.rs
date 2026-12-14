//! Capturar una página con Chromium sin ventana, sin tocar el navegador de la
//! persona: perfil propio y temporal, nada en pantalla. La captura se guarda
//! en una ruta fija por URL y dispositivo, así que capturar otra vez la misma
//! página enlaza sola con la versión anterior (antes/después).

use crate::marcar::Enfoque;
use crate::pasos::{self, Paso};
use crate::sesion::Sesion;
use base64::Engine;
use headless_chrome::protocol::cdp::{Emulation, Network, Page};
use headless_chrome::{Browser, LaunchOptions};
use sha2::{Digest, Sha256};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Dispositivo {
    Escritorio,
    Movil,
}

impl Dispositivo {
    /// Ancho y alto de la ventana en píxeles CSS, y escala de píxeles.
    pub fn ventana(self) -> (u32, u32, u32) {
        match self {
            Dispositivo::Escritorio => (1280, 800, 1),
            Dispositivo::Movil => (390, 844, 2),
        }
    }

    fn nombre(self) -> &'static str {
        match self {
            Dispositivo::Escritorio => "escritorio",
            Dispositivo::Movil => "movil",
        }
    }
}

#[derive(Clone, Copy)]
pub struct Captura<'a> {
    pub url: &'a str,
    pub dispositivo: Dispositivo,
    /// Pausa extra tras la carga, en ms, para animaciones o datos tardíos.
    pub espera_ms: u32,
    /// Selector CSS que tiene que aparecer antes de capturar.
    pub elemento: Option<&'a str>,
    /// Toda la página con scroll, no solo la ventana.
    pub pagina_completa: bool,
    pub sesion: Option<&'a Sesion>,
    /// Acciones antes de capturar (clics, texto, esperas).
    pub pasos: &'a [Paso],
}

#[derive(Debug)]
pub enum Error {
    SinChromium,
    UrlInvalida(String),
    Fallo(String),
    Diagrama(String),
    Io(std::io::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::SinChromium => write!(
                f,
                "no encuentro Chromium (instálalo o indica su ruta en VITRINA_CHROMIUM)"
            ),
            Error::UrlInvalida(u) => write!(f, "«{u}» no es una URL http(s) ni un archivo"),
            Error::Fallo(por) => write!(f, "Chromium no pudo capturar la página: {por}"),
            Error::Diagrama(por) => write!(f, "no pude dibujar el diagrama: {por}"),
            Error::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

pub const LIMITE: Duration = Duration::from_secs(60);
/// Más alto que esto, una captura de página completa se corta.
const ALTO_MAX: f64 = 12000.0;
const UA_MOVIL: &str = "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Mobile Safari/537.36";

/// El ejecutable de Chromium. El binario real, no el lanzador de /usr/bin, que
/// lee chromium-flags.conf (extensiones propias, flags de GPU) y no hace falta aquí.
pub fn chromium() -> Option<PathBuf> {
    if let Some(propio) = std::env::var_os("VITRINA_CHROMIUM").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(propio));
    }
    let candidatos = [
        "/usr/lib/chromium/chromium",
        "/usr/bin/chromium",
        "/usr/bin/google-chrome-stable",
    ];
    candidatos.iter().map(PathBuf::from).find(|p| p.is_file())
}

/// Normaliza lo que se pidió capturar: una URL http(s), o un archivo local
/// (un HTML generado, por ejemplo) que pasa a `file://`.
pub fn normalizar(destino: &str) -> Result<String, Error> {
    if destino.starts_with("http://") || destino.starts_with("https://") {
        return Ok(destino.to_string());
    }
    if destino.starts_with("file://") {
        return Ok(destino.to_string());
    }
    if let Ok(ruta) = Path::new(destino).canonicalize() {
        return Ok(format!("file://{}", ruta.display()));
    }
    // "localhost:3000" o "tareas.torre": se entiende como http.
    if !destino.contains(' ') && destino.contains(['.', ':']) {
        return Ok(format!("http://{destino}"));
    }
    Err(Error::UrlInvalida(destino.to_string()))
}

/// Un nombre de archivo legible y único para una URL o un título.
pub fn nombre_de(clave: &str) -> String {
    let legible: String = clave
        .split("://")
        .last()
        .unwrap_or(clave)
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .chars()
        .take(60)
        .collect();
    let hash = Sha256::digest(clave.as_bytes());
    let corto: String = hash.iter().take(3).map(|b| format!("{b:02x}")).collect();
    format!("{legible}-{corto}")
}

/// La ruta fija de la captura de esta URL en este dispositivo.
pub fn ruta_de(carpeta: &Path, url: &str, dispositivo: Dispositivo) -> PathBuf {
    carpeta
        .join("capturas")
        .join(format!("{}-{}.png", nombre_de(url), dispositivo.nombre()))
}

/// Cómo terminó la captura.
#[derive(Debug, PartialEq)]
pub enum Resultado {
    /// Con lo que se resaltó, si se resaltó algo dentro de la ventana.
    Hecha(Option<Enfoque>),
    /// La página mandó al login de Odoo: no hay sesión o caducó.
    PideLogin,
}

pub fn fallo(e: impl std::fmt::Display) -> Error {
    Error::Fallo(e.to_string())
}

/// Abre un Chromium sin ventana con `perfil` como carpeta propia.
pub fn abrir(perfil: &Path, ventana: (u32, u32)) -> Result<Browser, Error> {
    let chromium = chromium().ok_or(Error::SinChromium)?;
    let args: Vec<&OsStr> = [
        "--hide-scrollbars",
        "--disable-extensions",
        "--mute-audio",
        "--no-first-run",
        "--no-default-browser-check",
        "--disable-gpu",
    ]
    .into_iter()
    .map(OsStr::new)
    .collect();
    Browser::new(LaunchOptions {
        headless: true,
        path: Some(chromium),
        user_data_dir: Some(perfil.to_path_buf()),
        window_size: Some(ventana),
        idle_browser_timeout: LIMITE,
        args,
        ..LaunchOptions::default()
    })
    .map_err(fallo)
}

/// Guarda en `destino` (PNG) un recorte de la página, aunque no quepa en la ventana.
pub fn guardar_recorte(
    tab: &headless_chrome::Tab,
    recorte: Page::Viewport,
    destino: &Path,
) -> Result<(), Error> {
    let captura = tab
        .call_method(Page::CaptureScreenshot {
            format: Some(Page::CaptureScreenshotFormatOption::Png),
            quality: None,
            clip: Some(recorte),
            from_surface: Some(true),
            capture_beyond_viewport: Some(true),
            optimize_for_speed: None,
        })
        .map_err(fallo)?;
    let png = base64::engine::general_purpose::STANDARD
        .decode(captura.data)
        .map_err(fallo)?;
    if let Some(padre) = destino.parent() {
        std::fs::create_dir_all(padre)?;
    }
    std::fs::write(destino, png)?;
    Ok(())
}

/// Captura la página en `destino` (PNG) controlando Chromium por CDP: pone la
/// cookie de sesión si la hay, espera a que la página termine y a `elemento`
/// si se pidió, y captura la ventana o la página entera.
pub fn capturar(captura: &Captura<'_>, destino: &Path) -> Result<Resultado, Error> {
    if let Some(padre) = destino.parent() {
        std::fs::create_dir_all(padre)?;
    }
    let perfil = tempfile::tempdir()?;
    let (ancho, alto, escala) = captura.dispositivo.ventana();
    let movil = captura.dispositivo == Dispositivo::Movil;

    let navegador = abrir(perfil.path(), (ancho, alto))?;
    let tab = navegador.new_tab().map_err(fallo)?;
    tab.set_default_timeout(LIMITE);

    tab.call_method(Emulation::SetDeviceMetricsOverride {
        width: ancho,
        height: alto,
        device_scale_factor: f64::from(escala),
        mobile: movil,
        scale: None,
        screen_width: None,
        screen_height: None,
        position_x: None,
        position_y: None,
        dont_set_visible_size: None,
        screen_orientation: None,
        viewport: None,
        display_feature: None,
        device_posture: None,
    })
    .map_err(fallo)?;
    if movil {
        tab.set_user_agent(UA_MOVIL, None, None).map_err(fallo)?;
    }
    if let Some(sesion) = captura.sesion {
        tab.set_cookies(vec![Network::CookieParam {
            name: sesion.cookie.clone(),
            value: sesion.valor.clone(),
            url: Some(sesion.origen.clone()),
            domain: None,
            path: Some("/".into()),
            secure: None,
            http_only: Some(true),
            same_site: None,
            expires: None,
            priority: None,
            same_party: None,
            source_scheme: None,
            source_port: None,
            partition_key: None,
        }])
        .map_err(fallo)?;
    }

    tab.navigate_to(captura.url).map_err(fallo)?;
    tab.wait_until_navigated().map_err(fallo)?;
    let actual = tab.get_url();
    if actual.starts_with("chrome-error://") {
        return Err(Error::Fallo(format!(
            "no cargó {} (¿el servidor está arriba?)",
            captura.url
        )));
    }
    // Odoo manda al login sin sesión o con una caducada; si lo que se pidió
    // era justo el login, se captura tal cual.
    if actual.contains("/web/login") && !captura.url.contains("/web/login") {
        return Ok(Resultado::PideLogin);
    }

    if let Some(selector) = captura.elemento {
        tab.wait_for_element_with_custom_timeout(selector, Duration::from_secs(30))
            .map_err(|_| Error::Fallo(format!("no apareció «{selector}» en 30 s")))?;
    }
    esperar_quieta(&tab);
    pasos::ejecutar(&tab, captura.pasos, esperar_quieta).map_err(Error::Fallo)?;
    std::thread::sleep(Duration::from_millis(u64::from(captura.espera_ms)));

    let mut enfoque = None;
    if captura.pagina_completa {
        let metricas = tab
            .call_method(Page::GetLayoutMetrics(None))
            .map_err(fallo)?;
        let contenido = metricas.css_content_size;
        let recorte = Page::Viewport {
            x: 0.0,
            y: 0.0,
            width: contenido.width.max(f64::from(ancho)),
            height: contenido.height.clamp(1.0, ALTO_MAX),
            scale: 1.0,
        };
        guardar_recorte(&tab, recorte, destino)?;
    } else {
        enfoque = pasos::zona_resaltada(&tab, ancho * escala).map(|zona| Enfoque {
            zona,
            escala: escala as f32,
        });
        let png = tab
            .capture_screenshot(Page::CaptureScreenshotFormatOption::Png, None, None, true)
            .map_err(fallo)?;
        std::fs::write(destino, png)?;
    }
    Ok(Resultado::Hecha(enfoque))
}

/// Espera (hasta 10 s) a que el documento termine y no queden indicadores de
/// carga a la vista: los de Odoo y los habituales de otras apps.
fn esperar_quieta(tab: &headless_chrome::Tab) {
    const QUIETA: &str = "document.readyState === 'complete' && ![...document.querySelectorAll(\
        '.o_loading_indicator, .o_blockUI, [aria-busy=\"true\"]')].some(e => !e.__vitrinaVisto && e.checkVisibility() && e.offsetWidth * e.offsetHeight > 0)";
    let inicio = Instant::now();
    while inicio.elapsed() < Duration::from_secs(10) {
        let lista = tab
            .evaluate(QUIETA, false)
            .ok()
            .and_then(|r| r.value)
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        if lista {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    // Un indicador que sigue ahí tras todo el plazo es parte de la página: no se
    // vuelve a esperar en los pasos siguientes.
    let _ = tab.evaluate(
        "document.querySelectorAll('.o_loading_indicator, .o_blockUI, [aria-busy=\"true\"]')\
         .forEach(e => { e.__vitrinaVisto = true; })",
        false,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normaliza_urls_archivos_y_hosts_sueltos() {
        assert_eq!(normalizar("https://a.b/c").unwrap(), "https://a.b/c");
        assert_eq!(normalizar("tareas.torre").unwrap(), "http://tareas.torre");
        assert_eq!(
            normalizar("localhost:3000/x").unwrap(),
            "http://localhost:3000/x"
        );
        let tmp = tempfile::tempdir().unwrap();
        let html = tmp.path().join("p.html");
        std::fs::write(&html, "<p>hola</p>").unwrap();
        assert!(
            normalizar(html.to_str().unwrap())
                .unwrap()
                .starts_with("file:///")
        );
        assert!(matches!(
            normalizar("hola mundo"),
            Err(Error::UrlInvalida(_))
        ));
    }

    #[test]
    fn la_ruta_es_fija_por_url_y_dispositivo() {
        let c = Path::new("/h");
        let a = ruta_de(c, "http://tareas.torre/hoy", Dispositivo::Escritorio);
        assert_eq!(
            a,
            ruta_de(c, "http://tareas.torre/hoy", Dispositivo::Escritorio)
        );
        assert_ne!(a, ruta_de(c, "http://tareas.torre/hoy", Dispositivo::Movil));
        assert_ne!(
            a,
            ruta_de(c, "http://tareas.torre/todas", Dispositivo::Escritorio)
        );
        assert!(
            a.to_str()
                .unwrap()
                .starts_with("/h/capturas/tareas-torre-hoy-")
        );
    }
}
