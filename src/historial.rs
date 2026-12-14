//! El historial: cada imagen mostrada queda como un PNG en la carpeta de
//! vitrina y una línea en `historial.jsonl`, enlazada con su versión anterior.

use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

/// Una imagen ya preparada y guardada en el historial.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Entrada {
    /// Los primeros caracteres del SHA-256 del archivo original.
    pub id: String,
    /// El PNG que dibuja el terminal (ruta absoluta).
    pub png: PathBuf,
    pub ancho: u32,
    pub alto: u32,
    /// El archivo que se pidió mostrar (ruta absoluta).
    pub origen: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub titulo: Option<String>,
    /// El id de la versión anterior de este trabajo, si la hay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anterior: Option<String>,
    /// El id del archivo sin marcas ni recorte, si esta imagen los lleva.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    /// Las medidas antes de recortarla, si se recortó.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completa: Option<(u32, u32)>,
    /// Segundos desde 1970 (UTC).
    pub creado: u64,
}

pub struct Historial {
    dir: PathBuf,
}

impl Historial {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// La carpeta por defecto: `$XDG_STATE_HOME/vitrina` o `~/.local/state/vitrina`.
    pub fn carpeta_por_defecto() -> Option<PathBuf> {
        if let Some(estado) = std::env::var_os("XDG_STATE_HOME").filter(|v| !v.is_empty()) {
            return Some(PathBuf::from(estado).join("vitrina"));
        }
        std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state/vitrina"))
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn indice(&self) -> PathBuf {
        self.dir.join("historial.jsonl")
    }

    /// Todas las entradas, de la más antigua a la más reciente. Una línea
    /// dañada se salta en vez de tumbar el historial entero.
    pub fn entradas(&self) -> std::io::Result<Vec<Entrada>> {
        let archivo = match fs::File::open(self.indice()) {
            Ok(a) => a,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let mut todas = Vec::new();
        for linea in BufReader::new(archivo).lines() {
            if let Ok(entrada) = serde_json::from_str::<Entrada>(&linea?) {
                todas.push(entrada);
            }
        }
        Ok(todas)
    }

    /// La entrada más reciente con ese id.
    pub fn buscar(&self, id: &str) -> std::io::Result<Option<Entrada>> {
        let id = id.trim_start_matches('#');
        Ok(self.entradas()?.into_iter().rev().find(|e| e.id == id))
    }

    /// La última versión mostrada del mismo archivo con otro contenido: así,
    /// mostrar otra vez `captura.png` tras cambiarla enlaza con la anterior, y
    /// mostrarla igual con otra marca no.
    pub fn ultima_de(&self, origen: &Path, base: &str) -> std::io::Result<Option<Entrada>> {
        Ok(self
            .entradas()?
            .into_iter()
            .rev()
            .find(|e| e.origen == origen && e.base.as_deref().unwrap_or(&e.id) != base))
    }

    pub fn agregar(&self, entrada: &Entrada) -> std::io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let mut archivo = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.indice())?;
        let linea = serde_json::to_string(entrada).map_err(std::io::Error::other)?;
        writeln!(archivo, "{linea}")
    }
}
