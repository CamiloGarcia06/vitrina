//! vitrina: prepara las imágenes que Claude te muestra en el chat.
//!
//! El mod de Claude Code solo dibuja; todo el trabajo con archivos pasa aquí.
//! La salida es JSON en stdout; los errores, una línea en stderr y código 1.

mod capturar;
mod diagrama;
mod historial;
mod pasos;
mod preparar;
mod sesion;

use capturar::{Captura, Dispositivo, Resultado};
use clap::{Args, Parser, Subcommand};
use diagrama::Tema;
use historial::Historial;
use preparar::{ANCHO_MAX, Pedido};
use sesion::Almacen;
use std::path::PathBuf;
use std::process::ExitCode;

/// Lo que se espera en Odoo cuando no se pide otro elemento: el área de acciones.
const ELEMENTO_ODOO: &str = ".o_action_manager";
/// Las credenciales comunes de los Odoo locales de desarrollo.
const USUARIO_DEV: &str = "admin";
const CLAVE_DEV: &str = "admin";

#[derive(Parser)]
#[command(version, about = "Prepara imágenes para mostrarlas en Claude Code")]
struct Cli {
    /// Carpeta del historial (por defecto ~/.local/state/vitrina).
    #[arg(long, global = true, env = "VITRINA_DIR")]
    dir: Option<PathBuf>,
    #[command(subcommand)]
    orden: Orden,
}

#[derive(Subcommand)]
enum Orden {
    /// Convierte una imagen a PNG, la guarda en el historial e imprime su ficha.
    Preparar {
        ruta: PathBuf,
        #[arg(long)]
        titulo: Option<String>,
        /// Id de la versión anterior (#abc123...); sin él, la última del mismo archivo.
        #[arg(long)]
        anterior: Option<String>,
        #[arg(long, default_value_t = ANCHO_MAX)]
        ancho_max: u32,
    },
    /// Captura una página con Chromium sin ventana y la prepara como `preparar`.
    Capturar(OpcionesCaptura),
    /// Dibuja un diagrama Mermaid y lo prepara como `preparar`.
    Diagrama(OpcionesDiagrama),
    /// Inicia sesión en un Odoo local sin navegador y la guarda para las capturas.
    Login {
        /// URL de Odoo (localhost:8069, http://odoo.torre).
        url: String,
        /// Base de datos; sin ella, la única que tenga el servidor.
        #[arg(long)]
        db: Option<String>,
        #[arg(long, default_value = USUARIO_DEV)]
        usuario: String,
        #[arg(long, default_value = CLAVE_DEV)]
        clave: String,
    },
    /// Las últimas imágenes mostradas, de la más reciente a la más antigua.
    Historial {
        #[arg(short = 'n', long, default_value_t = 20)]
        cuantas: usize,
    },
}

#[derive(Args)]
struct OpcionesCaptura {
    /// URL, host suelto (tareas.torre, localhost:3000) o archivo HTML.
    destino: String,
    #[arg(long, value_enum, default_value = "escritorio")]
    dispositivo: Dispositivo,
    #[arg(long)]
    titulo: Option<String>,
    #[arg(long)]
    anterior: Option<String>,
    /// Pausa extra tras la carga, en milisegundos.
    #[arg(long, default_value_t = 400)]
    esperar: u32,
    /// Selector CSS que tiene que aparecer antes de capturar.
    #[arg(long)]
    elemento: Option<String>,
    /// Toda la página con scroll, no solo la ventana.
    #[arg(long)]
    pagina_completa: bool,
    /// Acciones antes de capturar, en JSON: [{"clic_texto":"Guardar"}, {"esperar":".o_dialog"}].
    #[arg(long)]
    pasos: Option<String>,
}

#[derive(Args)]
struct OpcionesDiagrama {
    /// Archivo .mmd, o Markdown con bloques ```mermaid.
    #[arg(required_unless_present = "codigo", conflicts_with = "codigo")]
    ruta: Option<PathBuf>,
    /// El código Mermaid, en vez de un archivo.
    #[arg(long)]
    codigo: Option<String>,
    /// Cuál de los diagramas del Markdown, si tiene varios (desde 1).
    #[arg(long)]
    bloque: Option<usize>,
    #[arg(long, value_enum, default_value = "oscuro")]
    tema: Tema,
    /// Pie de la imagen; con --codigo, el mismo título enlaza con la versión anterior.
    #[arg(long)]
    titulo: Option<String>,
    #[arg(long)]
    anterior: Option<String>,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let Some(dir) = cli.dir.or_else(Historial::carpeta_por_defecto) else {
        eprintln!("vitrina: no sé dónde guardar el historial (falta HOME)");
        return ExitCode::FAILURE;
    };
    let historial = Historial::new(dir);

    let salida =
        match cli.orden {
            Orden::Preparar {
                ruta,
                titulo,
                anterior,
                ancho_max,
            } => a_json(
                preparar::preparar(
                    &historial,
                    Pedido {
                        origen: &ruta,
                        titulo,
                        anterior,
                        ancho_max,
                    },
                )
                .map_err(|e| e.to_string()),
            ),
            Orden::Capturar(opciones) => capturar_y_preparar(&historial, opciones),
            Orden::Diagrama(opciones) => dibujar_y_preparar(&historial, opciones),
            Orden::Login {
                url,
                db,
                usuario,
                clave,
            } => login(&historial, &url, db.as_deref(), &usuario, &clave),
            Orden::Historial { cuantas } => historial
                .entradas()
                .map_err(|e| e.to_string())
                .and_then(|mut todas| {
                    todas.reverse();
                    todas.truncate(cuantas);
                    a_json(Ok(todas))
                }),
        };

    match salida {
        Ok(json) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("vitrina: {e}");
            ExitCode::FAILURE
        }
    }
}

fn a_json<T: serde::Serialize>(valor: Result<T, String>) -> Result<String, String> {
    valor.and_then(|v| serde_json::to_string(&v).map_err(|e| e.to_string()))
}

fn login(
    historial: &Historial,
    url: &str,
    db: Option<&str>,
    usuario: &str,
    clave: &str,
) -> Result<String, String> {
    let url = capturar::normalizar(url).map_err(|e| e.to_string())?;
    let sesion = sesion::login_odoo(&url, db, usuario, clave).map_err(|e| e.to_string())?;
    Almacen::new(historial.dir())
        .guardar(&sesion)
        .map_err(|e| e.to_string())?;
    // La clave y la cookie no salen por stdout: solo a qué quedó conectado.
    Ok(
        serde_json::json!({ "origen": sesion.origen, "db": sesion.db, "usuario": sesion.usuario })
            .to_string(),
    )
}

fn capturar_y_preparar(historial: &Historial, o: OpcionesCaptura) -> Result<String, String> {
    let url = capturar::normalizar(&o.destino).map_err(|e| e.to_string())?;
    let png = capturar::ruta_de(historial.dir(), &url, o.dispositivo);
    let almacen = Almacen::new(historial.dir());
    let pasos = o
        .pasos
        .as_deref()
        .map(pasos::leer)
        .transpose()?
        .unwrap_or_default();
    let mut sesion = almacen.para(&url);
    // Un Odoo sin sesión guardada: se entra antes de abrir Chromium, así la
    // primera captura no pasa por el login. Si falla, el intento normal decide.
    // Solo en local: a un servidor público no se le prueban credenciales.
    if sesion.is_none()
        && url.starts_with("http")
        && sesion::es_local(&url)
        && sesion::es_odoo(&url)
        && let Ok(nueva) = sesion::login_odoo(&url, None, USUARIO_DEV, CLAVE_DEV)
    {
        almacen.guardar(&nueva).map_err(|e| e.to_string())?;
        sesion = Some(nueva);
    }

    let intento = |sesion: Option<&sesion::Sesion>| {
        // Con sesión de Odoo y sin elemento pedido, se espera el área de acciones.
        let elemento = o.elemento.as_deref().or(sesion.map(|_| ELEMENTO_ODOO));
        capturar::capturar(
            &Captura {
                url: &url,
                dispositivo: o.dispositivo,
                espera_ms: o.esperar,
                elemento,
                pagina_completa: o.pagina_completa,
                sesion,
                pasos: &pasos,
            },
            &png,
        )
        .map_err(|e| e.to_string())
    };
    if intento(sesion.as_ref())? == Resultado::PideLogin {
        // Sin sesión: se entra con las credenciales comunes de desarrollo.
        // Con sesión caducada o de otro proyecto: se renueva. Sin navegador, y
        // se repite una sola vez.
        let nueva = match &sesion {
            Some(vieja) => sesion::renovar(vieja),
            None if !sesion::es_local(&url) => {
                return Err(
                    "la página pide iniciar sesión y no es un servidor local: no pruebo \
                     credenciales por mi cuenta (usa `vitrina login` si es de desarrollo)"
                        .into(),
                );
            }
            None => sesion::login_odoo(&url, None, USUARIO_DEV, CLAVE_DEV),
        }
        .map_err(|e| format!("la página pide iniciar sesión y no pude entrar: {e}"))?;
        almacen.guardar(&nueva).map_err(|e| e.to_string())?;
        if intento(Some(&nueva))? == Resultado::PideLogin {
            return Err("la sesión nueva sigue mandando al login".into());
        }
    }

    let titulo = o.titulo.or_else(|| {
        let sufijo = match o.dispositivo {
            Dispositivo::Movil => " (móvil)",
            Dispositivo::Escritorio => "",
        };
        Some(format!("{url}{sufijo}"))
    });
    a_json(
        preparar::preparar(
            historial,
            Pedido {
                origen: &png,
                titulo,
                anterior: o.anterior,
                ancho_max: ANCHO_MAX,
            },
        )
        .map_err(|e| e.to_string()),
    )
}

fn dibujar_y_preparar(historial: &Historial, o: OpcionesDiagrama) -> Result<String, String> {
    // La clave dice qué diagrama es "el mismo": el archivo y su bloque, o el título.
    let (texto, clave, nombre) = match (&o.ruta, o.codigo) {
        (Some(ruta), _) => {
            let error = |e| format!("no pude leer {}: {e}", ruta.display());
            let completa = ruta.canonicalize().map_err(error)?;
            let texto = std::fs::read_to_string(&completa).map_err(error)?;
            let nombre = completa
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let clave = format!("{}#{}", completa.display(), o.bloque.unwrap_or(1));
            (texto, clave, nombre)
        }
        (None, Some(codigo)) => {
            let clave = o.titulo.clone().unwrap_or_else(|| codigo.clone());
            (codigo, clave, "Diagrama".to_string())
        }
        (None, None) => return Err("falta el archivo o --codigo".into()),
    };
    let codigo = diagrama::codigo_de(&texto, o.bloque)?;
    let png = diagrama::ruta_de(historial.dir(), &clave);
    diagrama::dibujar(&codigo, o.tema, &png).map_err(|e| e.to_string())?;

    a_json(
        preparar::preparar(
            historial,
            Pedido {
                origen: &png,
                titulo: o.titulo.or(Some(nombre)),
                anterior: o.anterior,
                ancho_max: ANCHO_MAX,
            },
        )
        .map_err(|e| e.to_string()),
    )
}
