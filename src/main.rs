//! vitrina: prepara las imágenes que Claude te muestra en el chat.
//!
//! El mod de Claude Code solo dibuja; todo el trabajo con archivos pasa aquí.
//! La salida es JSON en stdout; los errores, una línea en stderr y código 1.

mod capturar;
mod copia;
mod demo;
mod diagrama;
mod historial;
mod marcar;
mod pasos;
mod preparar;
mod puente;
mod revision;
mod sesion;
mod video;

use capturar::{Captura, Dispositivo, Resultado};
use clap::{Args, Parser, Subcommand};
use diagrama::Tema;
use historial::Historial;
use marcar::Enfoque;
use preparar::{ANCHO_MAX, Pedido, Senales};
use sesion::Almacen;
use std::path::{Path, PathBuf};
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
        /// Recuadros en píxeles de la imagen, en JSON:
        /// [{"x":300,"y":113,"ancho":108,"alto":33,"color":"rojo","texto":"Ya no aparece"}].
        #[arg(long)]
        marcas: Option<String>,
        /// Con marcas, la imagen entera en vez de solo la zona señalada.
        #[arg(long)]
        completa: bool,
    },
    /// Captura una página con Chromium sin ventana y la prepara como `preparar`.
    Capturar(OpcionesCaptura),
    /// Dibuja un diagrama Mermaid y lo prepara como `preparar`.
    Diagrama(OpcionesDiagrama),
    /// Saca los cuadros de un video o GIF para reproducirlo en el chat (usa ffmpeg).
    Video {
        ruta: PathBuf,
        #[arg(long)]
        titulo: Option<String>,
        /// Segundo en el que empieza.
        #[arg(long, default_value_t = 0.0)]
        desde: f64,
        /// Cuántos segundos, hasta 60.
        #[arg(long, default_value_t = 30.0)]
        duracion: f64,
        /// Cuadros por segundo, hasta 20.
        #[arg(long, default_value_t = 10)]
        fps: u32,
    },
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
    /// Copia desechable de un Odoo en Docker, para grabar sin tocar el original.
    #[command(subcommand)]
    Copia(OrdenCopia),
    /// Graba un video que explica algo, a partir de un guion JSON.
    Demo {
        guion: PathBuf,
        /// El MP4 que se crea.
        #[arg(long)]
        salida: PathBuf,
        /// Retoma desde esta escena (la primera es 1) sin repetir las anteriores.
        #[arg(long, default_value_t = 1)]
        desde: usize,
        /// Para en esta escena sin armar el video, para seguir luego con --desde.
        #[arg(long)]
        hasta: Option<usize>,
    },
    /// Lo que cambió en la rama, con su spec de nybo si la tiene, para el panel /revision.
    Revision {
        /// Una carpeta del repositorio.
        #[arg(default_value = ".")]
        carpeta: PathBuf,
    },
    /// Abre Claude Code con imágenes dentro de herdr; en otra terminal, tal cual.
    #[command(disable_help_flag = true)]
    Claude {
        /// Lo que se le pasa a `claude` sin cambios.
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        argumentos: Vec<std::ffi::OsString>,
    },
    /// Las últimas imágenes mostradas, de la más reciente a la más antigua.
    Historial {
        #[arg(short = 'n', long, default_value_t = 20)]
        cuantas: usize,
    },
}

#[derive(Subcommand)]
enum OrdenCopia {
    /// Levanta la copia e imprime su URL y sus usuarios.
    Subir {
        /// El contenedor de Odoo que se copia (puede estar apagado).
        #[arg(long)]
        web: String,
        /// La base de datos que se copia.
        #[arg(long)]
        base: String,
        /// El contenedor de PostgreSQL; sin él, el del mismo docker compose.
        #[arg(long)]
        bd: Option<String>,
        #[arg(long, default_value_t = 8169)]
        puerto: u16,
        /// Otra carpeta para un montaje, como carpeta:destino (p. ej. el código de un worktree).
        #[arg(long)]
        montar: Vec<String>,
        /// Módulos que se actualizan al arrancar, separados por comas.
        #[arg(long)]
        actualizar: Option<String>,
    },
    /// Borra la copia y apaga la base de datos si la encendió `subir`.
    Bajar,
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
    /// Con algo resaltado, la ventana entera en vez de solo esa zona.
    #[arg(long)]
    completa: bool,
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
    if let Orden::Claude { argumentos } = &cli.orden {
        return puente::claude(argumentos).unwrap_or_else(|e| {
            eprintln!("vitrina: {e}");
            ExitCode::FAILURE
        });
    }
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
                marcas,
                completa,
            } => leer_marcas(marcas.as_deref()).and_then(|marcas| {
                a_json(
                    preparar::preparar(
                        &historial,
                        Pedido {
                            origen: &ruta,
                            titulo,
                            anterior,
                            ancho_max,
                            senales: Senales {
                                marcas: &marcas,
                                enfoque: None,
                                completa,
                            },
                        },
                    )
                    .map_err(|e| e.to_string()),
                )
            }),
            Orden::Capturar(opciones) => capturar_y_preparar(&historial, opciones),
            Orden::Diagrama(opciones) => dibujar_y_preparar(&historial, opciones),
            Orden::Video {
                ruta,
                titulo,
                desde,
                duracion,
                fps,
            } => a_json(video::preparar(
                &historial,
                video::Pedido {
                    origen: &ruta,
                    titulo,
                    desde,
                    duracion,
                    fps,
                },
            )),
            Orden::Login {
                url,
                db,
                usuario,
                clave,
            } => login(&historial, &url, db.as_deref(), &usuario, &clave),
            Orden::Copia(OrdenCopia::Subir {
                web,
                base,
                bd,
                puerto,
                montar,
                actualizar,
            }) => subir_copia(
                &historial,
                &copia::Opciones {
                    web,
                    base,
                    contenedor_bd: bd,
                    puerto,
                    montar,
                    actualizar,
                },
            ),
            Orden::Copia(OrdenCopia::Bajar) => {
                copia::bajar(historial.dir()).map(|()| r#"{"copia":"borrada"}"#.to_string())
            }
            Orden::Demo {
                guion,
                salida,
                desde,
                hasta,
            } => a_json(demo::grabar(
                &historial,
                &guion,
                &salida,
                desde,
                hasta,
                &Navegador(&historial),
            )),
            Orden::Revision { carpeta } => a_json(revision::revisar(&carpeta)),
            Orden::Claude { .. } => unreachable!("se atiende antes"),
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

fn leer_marcas(json: Option<&str>) -> Result<Vec<marcar::Marca>, String> {
    json.map(marcar::leer)
        .transpose()
        .map(Option::unwrap_or_default)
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
    let pasos = o
        .pasos
        .as_deref()
        .map(pasos::leer)
        .transpose()?
        .unwrap_or_default();
    let enfoque = capturar_con_sesion(
        historial,
        Captura {
            url: &url,
            dispositivo: o.dispositivo,
            espera_ms: o.esperar,
            elemento: o.elemento.as_deref(),
            pagina_completa: o.pagina_completa,
            sesion: None,
            pasos: &pasos,
        },
        &png,
    )?;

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
                senales: Senales {
                    marcas: &[],
                    enfoque,
                    completa: o.completa,
                },
            },
        )
        .map_err(|e| e.to_string()),
    )
}

/// Captura con la sesión de Odoo guardada; entra o la renueva si hace falta.
fn capturar_con_sesion(
    historial: &Historial,
    pedida: Captura<'_>,
    png: &Path,
) -> Result<Option<Enfoque>, String> {
    let url = pedida.url;
    let almacen = Almacen::new(historial.dir());
    let mut sesion = almacen.para(url);
    // Un Odoo sin sesión guardada: se entra antes de abrir Chromium, así la
    // primera captura no pasa por el login. Si falla, el intento normal decide.
    // Solo en local: a un servidor público no se le prueban credenciales.
    if sesion.is_none()
        && url.starts_with("http")
        && sesion::es_local(url)
        && sesion::es_odoo(url)
        && let Ok(nueva) = sesion::login_odoo(url, None, USUARIO_DEV, CLAVE_DEV)
    {
        almacen.guardar(&nueva).map_err(|e| e.to_string())?;
        sesion = Some(nueva);
    }

    let intento = |sesion: Option<&sesion::Sesion>| {
        // Con sesión de Odoo y sin elemento pedido, se espera el área de acciones.
        let elemento = pedida.elemento.or(sesion.map(|_| ELEMENTO_ODOO));
        capturar::capturar(
            &Captura {
                elemento,
                sesion,
                ..pedida
            },
            png,
        )
        .map_err(|e| e.to_string())
    };
    if let Resultado::Hecha(enfoque) = intento(sesion.as_ref())? {
        return Ok(enfoque);
    }
    // Sin sesión: se entra con las credenciales comunes de desarrollo.
    // Con sesión caducada o de otro proyecto: se renueva. Sin navegador, y
    // se repite una sola vez.
    let nueva = match &sesion {
        Some(vieja) => sesion::renovar(vieja),
        None if !sesion::es_local(url) => {
            return Err(
                "la página pide iniciar sesión y no es un servidor local: no pruebo \
                 credenciales por mi cuenta (usa `vitrina login` si es de desarrollo)"
                    .into(),
            );
        }
        None => sesion::login_odoo(url, None, USUARIO_DEV, CLAVE_DEV),
    }
    .map_err(|e| format!("la página pide iniciar sesión y no pude entrar: {e}"))?;
    almacen.guardar(&nueva).map_err(|e| e.to_string())?;
    match intento(Some(&nueva))? {
        Resultado::Hecha(enfoque) => Ok(enfoque),
        Resultado::PideLogin => Err("la sesión nueva sigue mandando al login".into()),
    }
}

/// Lo que `demo` necesita del navegador.
struct Navegador<'a>(&'a Historial);

impl demo::Camara for Navegador<'_> {
    fn entrar(&self, base: &str, usuario: &str, clave: Option<&str>) -> Result<(), String> {
        login(self.0, base, None, usuario, clave.unwrap_or(CLAVE_DEV)).map(|_| ())
    }

    fn capturar(&self, url: &str, pasos: &[pasos::Paso], destino: &Path) -> Result<(), String> {
        let url = capturar::normalizar(url).map_err(|e| e.to_string())?;
        self.fotografiar(&url, pasos, false, destino)
    }

    fn dibujar_html(&self, html: &Path, destino: &Path) -> Result<(), String> {
        let url = capturar::normalizar(&html.display().to_string()).map_err(|e| e.to_string())?;
        self.fotografiar(&url, &[], true, destino)
    }
}

impl Navegador<'_> {
    fn fotografiar(
        &self,
        url: &str,
        pasos: &[pasos::Paso],
        pagina_completa: bool,
        destino: &Path,
    ) -> Result<(), String> {
        let captura = Captura {
            url,
            dispositivo: Dispositivo::Escritorio,
            espera_ms: 400,
            elemento: None,
            pagina_completa,
            sesion: None,
            pasos,
        };
        capturar_con_sesion(self.0, captura, destino).map(|_| ())
    }
}

fn subir_copia(historial: &Historial, o: &copia::Opciones) -> Result<String, String> {
    let copia = copia::subir(historial.dir(), o)?;
    login(
        historial,
        &copia.url,
        Some(copia.base),
        &copia.admin,
        copia.clave,
    )?;
    a_json(Ok(copia))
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
                senales: Senales::default(),
            },
        )
        .map_err(|e| e.to_string()),
    )
}
