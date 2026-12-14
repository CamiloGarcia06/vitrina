//! Videos para el chat: `ffmpeg` saca los cuadros como PNG y el mod los va
//! pasando. Así el video nunca llega al modelo y la terminal solo lee archivos.
//!
//! Los cuadros viven en `videos/<id>/` y solo se guardan los de los últimos
//! videos: si faltan, se vuelven a sacar del original.

use crate::historial::{Entrada, Historial};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const ANCHO_MAX: u32 = 960;
/// Lo más largo que se reproduce en el chat; el resto, en un reproductor.
const DURACION_MAX: f64 = 60.0;
const FPS_MAX: u32 = 20;
/// De cuántos videos se conservan los cuadros.
const VIDEOS_GUARDADOS: usize = 5;

pub struct Pedido<'a> {
    pub origen: &'a Path,
    pub titulo: Option<String>,
    /// Segundo en el que empieza.
    pub desde: f64,
    pub duracion: f64,
    pub fps: u32,
}

#[derive(Debug, Serialize)]
pub struct Video {
    pub carpeta: PathBuf,
    /// Los cuadros son `0001.png` … hasta este número.
    pub cuadros: usize,
    pub fps: u32,
    pub desde: f64,
    /// Lo que se pidió reproducir, en segundos.
    pub duracion: f64,
    /// Lo que dura el original, si el archivo lo dice.
    pub total: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct Preparado {
    #[serde(flatten)]
    pub entrada: Entrada,
    /// Siempre vacía: un video no se compara lado a lado.
    pub version_anterior: Option<Entrada>,
    pub video: Video,
}

pub fn preparar(historial: &Historial, pedido: Pedido<'_>) -> Result<Preparado, String> {
    validar(&pedido)?;
    let origen = pedido
        .origen
        .canonicalize()
        .map_err(|_| format!("no existe {}", pedido.origen.display()))?;
    let id = id_de(&origen, &pedido).map_err(|e| e.to_string())?;
    let videos = historial.dir().join("videos");
    let carpeta = videos.join(&id);
    if !carpeta.is_dir() {
        std::fs::create_dir_all(&videos).map_err(|e| e.to_string())?;
        // Se sacan aparte y se mueven al final: una carpeta con su nombre
        // definitivo siempre está completa.
        let temporal = tempfile::tempdir_in(&videos).map_err(|e| e.to_string())?;
        sacar_cuadros(&origen, &pedido, temporal.path())?;
        if contar(temporal.path()) == 0 {
            return Err(format!(
                "no hay video desde el segundo {} en {}",
                pedido.desde,
                origen.display()
            ));
        }
        let lista = temporal.keep();
        if let Err(e) = std::fs::rename(&lista, &carpeta) {
            let _ = std::fs::remove_dir_all(&lista);
            // Otra sesión pudo sacar los mismos cuadros a la vez.
            if !carpeta.is_dir() {
                return Err(e.to_string());
            }
        }
        podar(&videos, &carpeta);
    }
    let cuadros = contar(&carpeta);

    // La portada es el cuadro del medio: el primero suele salir en blanco.
    let png = historial.dir().join(format!("{id}.png"));
    let medio = carpeta.join(nombre_cuadro(cuadros / 2 + 1));
    std::fs::copy(&medio, &png).map_err(|e| e.to_string())?;
    let (ancho, alto) = image::image_dimensions(&png).map_err(|e| e.to_string())?;

    let entrada = Entrada {
        id,
        png,
        ancho,
        alto,
        origen: origen.clone(),
        titulo: pedido.titulo,
        anterior: None,
        base: None,
        completa: None,
        creado: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
    };
    historial.agregar(&entrada).map_err(|e| e.to_string())?;

    Ok(Preparado {
        entrada,
        version_anterior: None,
        video: Video {
            carpeta,
            cuadros,
            fps: pedido.fps,
            desde: pedido.desde,
            duracion: pedido.duracion,
            total: duracion_de(&origen),
        },
    })
}

fn validar(p: &Pedido<'_>) -> Result<(), String> {
    if !p.desde.is_finite() || p.desde < 0.0 {
        return Err("--desde tiene que ser 0 o más segundos".into());
    }
    if !p.duracion.is_finite() || p.duracion <= 0.0 || p.duracion > DURACION_MAX {
        return Err(format!(
            "--duracion tiene que ser mayor que 0 y hasta {DURACION_MAX} segundos"
        ));
    }
    if !(1..=FPS_MAX).contains(&p.fps) {
        return Err(format!("--fps tiene que ir de 1 a {FPS_MAX}"));
    }
    Ok(())
}

/// El mismo archivo con las mismas opciones da el mismo id; si el archivo
/// cambia, cambia el id.
fn id_de(origen: &Path, p: &Pedido<'_>) -> std::io::Result<String> {
    let datos = std::fs::metadata(origen)?;
    let cambiado = datos
        .modified()?
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let clave = format!(
        "{}|{}|{cambiado}|{}|{}|{}",
        origen.display(),
        datos.len(),
        p.desde,
        p.duracion,
        p.fps
    );
    let hash = Sha256::digest(clave.as_bytes());
    Ok(hash.iter().take(5).map(|b| format!("{b:02x}")).collect())
}

fn nombre_cuadro(n: usize) -> String {
    format!("{n:04}.png")
}

fn contar(carpeta: &Path) -> usize {
    std::fs::read_dir(carpeta)
        .map(|d| {
            d.flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x == "png"))
                .count()
        })
        .unwrap_or(0)
}

fn sacar_cuadros(origen: &Path, p: &Pedido<'_>, destino: &Path) -> Result<(), String> {
    let salida = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error"])
        // Solo archivos: una lista de reproducción no puede traer nada de la red.
        .args(["-protocol_whitelist", "file"])
        .args(["-ss", &p.desde.to_string(), "-t", &p.duracion.to_string()])
        .arg("-i")
        .arg(origen)
        .args(["-map", "0:v:0", "-an", "-vf"])
        .arg(format!(
            "fps={},scale='min({ANCHO_MAX},iw)':-2:flags=lanczos",
            p.fps
        ))
        .args(["-pix_fmt", "rgb24"])
        .arg(destino.join("%04d.png"))
        .stdin(Stdio::null())
        .output()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => {
                "no encuentro ffmpeg (instálalo para ver videos)".to_string()
            }
            _ => e.to_string(),
        })?;
    if salida.status.success() {
        return Ok(());
    }
    let error = String::from_utf8_lossy(&salida.stderr);
    if error.contains("matches no streams") {
        return Err(format!("{} no tiene video", origen.display()));
    }
    Err(format!(
        "ffmpeg no pudo leer el video: {}",
        error.lines().last().unwrap_or("sin detalles")
    ))
}

fn duracion_de(origen: &Path) -> Option<f64> {
    let salida = Command::new("ffprobe")
        .args(["-v", "error", "-protocol_whitelist", "file"])
        .args(["-show_entries", "format=duration", "-of", "csv=p=0"])
        .arg(origen)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    String::from_utf8_lossy(&salida.stdout).trim().parse().ok()
}

/// Borra los cuadros de los videos más viejos (nunca los de `actual`).
fn podar(videos: &Path, actual: &Path) {
    let Ok(entradas) = std::fs::read_dir(videos) else {
        return;
    };
    let mut carpetas: Vec<(SystemTime, PathBuf)> = entradas
        .flatten()
        .filter(|e| es_id(&e.file_name().to_string_lossy()) && e.path() != actual)
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    carpetas.sort_by_key(|(fecha, _)| std::cmp::Reverse(*fecha));
    for (_, vieja) in carpetas.into_iter().skip(VIDEOS_GUARDADOS - 1) {
        let _ = std::fs::remove_dir_all(vieja);
    }
}

/// Solo se borran carpetas que creó vitrina: las que se llaman como un id.
fn es_id(nombre: &str) -> bool {
    nombre.len() == 10 && nombre.chars().all(|c| c.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pedido(origen: &Path) -> Pedido<'_> {
        Pedido {
            origen,
            titulo: None,
            desde: 0.0,
            duracion: 30.0,
            fps: 10,
        }
    }

    #[test]
    fn el_id_cambia_con_el_tramo_y_con_el_archivo() {
        let dir = tempfile::tempdir().unwrap();
        let archivo = dir.path().join("a.mp4");
        std::fs::write(&archivo, "uno").unwrap();
        let id = id_de(&archivo, &pedido(&archivo)).unwrap();
        assert!(es_id(&id));
        assert_eq!(id, id_de(&archivo, &pedido(&archivo)).unwrap());
        let otro = Pedido {
            desde: 2.0,
            ..pedido(&archivo)
        };
        assert_ne!(id, id_de(&archivo, &otro).unwrap());
        std::fs::write(&archivo, "cambiado").unwrap();
        assert_ne!(id, id_de(&archivo, &pedido(&archivo)).unwrap());
    }

    #[test]
    fn rechaza_tramos_imposibles() {
        let ruta = Path::new("/x.mp4");
        for malo in [
            Pedido {
                desde: -1.0,
                ..pedido(ruta)
            },
            Pedido {
                duracion: 0.0,
                ..pedido(ruta)
            },
            Pedido {
                duracion: 61.0,
                ..pedido(ruta)
            },
            Pedido {
                fps: 0,
                ..pedido(ruta)
            },
        ] {
            assert!(validar(&malo).is_err());
        }
        assert!(validar(&pedido(ruta)).is_ok());
    }

    #[test]
    fn la_poda_deja_los_ultimos_y_no_toca_lo_ajeno() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..8 {
            std::fs::create_dir(dir.path().join(format!("{i:010}"))).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        std::fs::create_dir(dir.path().join("de-la-persona")).unwrap();
        // El actual se queda aunque sea el más viejo.
        let actual = dir.path().join("0000000000");
        podar(dir.path(), &actual);
        assert!(actual.is_dir());
        assert!(dir.path().join("0000000007").is_dir());
        assert!(!dir.path().join("0000000001").is_dir());
        assert!(dir.path().join("de-la-persona").is_dir());
        let quedan = std::fs::read_dir(dir.path()).unwrap().count();
        assert_eq!(quedan, VIDEOS_GUARDADOS + 1);
    }
}
