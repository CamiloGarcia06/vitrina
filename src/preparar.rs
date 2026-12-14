//! Preparar una imagen para dibujarla: leerla, reducirla si es más ancha de
//! lo que el terminal va a usar, guardarla como PNG y anotarla en el historial.

use crate::historial::{Entrada, Historial};
use crate::marcar::{self, Enfoque, Marca};
use image::imageops::FilterType;
use image::{GenericImageView, ImageFormat};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Más ancho que esto no aporta nada en un terminal y cuesta memoria.
pub const ANCHO_MAX: u32 = 2400;
const LARGO_ID: usize = 10;

#[derive(Debug)]
pub enum Error {
    NoExiste(PathBuf),
    NoEsImagen(PathBuf, String),
    Marcas(String),
    AnteriorDesconocida(String),
    Io(std::io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NoExiste(p) => write!(f, "no existe el archivo {}", p.display()),
            Error::NoEsImagen(p, por) => {
                write!(
                    f,
                    "{} no es una imagen que vitrina sepa leer ({por})",
                    p.display()
                )
            }
            Error::Marcas(por) => write!(f, "{por}"),
            Error::AnteriorDesconocida(id) => {
                write!(f, "no hay ninguna imagen #{id} en el historial")
            }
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

#[derive(Default)]
pub struct Senales<'a> {
    /// Recuadros que se dibujan sobre la imagen.
    pub marcas: &'a [Marca],
    /// Lo que la captura ya trae resaltado.
    pub enfoque: Option<Enfoque>,
    /// No recortar alrededor de lo señalado.
    pub completa: bool,
}

pub struct Pedido<'a> {
    pub origen: &'a Path,
    pub titulo: Option<String>,
    /// Id explícito de la versión anterior; sin él se busca la última del mismo archivo.
    pub anterior: Option<String>,
    pub ancho_max: u32,
    pub senales: Senales<'a>,
}

/// Lo que recibe el mod: la imagen lista y, si la hay, su versión anterior.
#[derive(Debug, Serialize)]
pub struct Preparada {
    #[serde(flatten)]
    pub entrada: Entrada,
    pub version_anterior: Option<Entrada>,
}

pub fn preparar(historial: &Historial, pedido: Pedido<'_>) -> Result<Preparada, Error> {
    let origen = pedido
        .origen
        .canonicalize()
        .map_err(|_| Error::NoExiste(pedido.origen.to_path_buf()))?;
    let bytes = std::fs::read(&origen)?;
    let base = id_de(&bytes);

    let version_anterior = match &pedido.anterior {
        Some(id_anterior) => Some(historial.buscar(id_anterior)?.ok_or_else(|| {
            Error::AnteriorDesconocida(id_anterior.trim_start_matches('#').into())
        })?),
        None => historial.ultima_de(&origen, &base)?,
    };

    let mut imagen = image::load_from_memory(&bytes)
        .map_err(|e| Error::NoEsImagen(origen.clone(), e.to_string()))?;
    let Senales {
        marcas,
        enfoque,
        completa,
    } = pedido.senales;
    let enfoque = marcar::marcar(&mut imagen, marcas)
        .map_err(Error::Marcas)?
        .or(enfoque);
    let medidas = imagen.dimensions();
    let recorte = enfoque
        .filter(|_| !completa)
        .and_then(|e| marcar::recorte(e, medidas));
    if let Some(r) = recorte {
        imagen = imagen.crop_imm(r.x, r.y, r.ancho, r.alto);
    }
    // Señalada o recortada ya es otra imagen: no puede compartir id ni archivo.
    let retocada = !marcas.is_empty() || recorte.is_some();
    let id = if retocada {
        id_de(format!("{base} {marcas:?} {recorte:?}").as_bytes())
    } else {
        base.clone()
    };
    let imagen = if imagen.width() > pedido.ancho_max {
        imagen.resize(pedido.ancho_max, u32::MAX, FilterType::Lanczos3)
    } else {
        imagen
    };
    let (ancho, alto) = imagen.dimensions();

    std::fs::create_dir_all(historial.dir())?;
    let png = historial.dir().join(format!("{id}.png"));
    imagen
        .save_with_format(&png, ImageFormat::Png)
        .map_err(|e| Error::Io(std::io::Error::other(e)))?;

    let entrada = Entrada {
        id,
        png,
        ancho,
        alto,
        origen,
        titulo: pedido.titulo,
        anterior: version_anterior.as_ref().map(|e| e.id.clone()),
        base: retocada.then_some(base),
        completa: recorte.map(|_| medidas),
        creado: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
    };
    historial.agregar(&entrada)?;

    Ok(Preparada {
        entrada,
        version_anterior,
    })
}

fn id_de(bytes: &[u8]) -> String {
    let hash = Sha256::digest(bytes);
    hash.iter().map(|b| format!("{b:02x}")).collect::<String>()[..LARGO_ID].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    fn imagen(dir: &Path, nombre: &str, ancho: u32, alto: u32, color: u8) -> PathBuf {
        let ruta = dir.join(nombre);
        RgbImage::from_pixel(ancho, alto, Rgb([color, 0, 0]))
            .save(&ruta)
            .unwrap();
        ruta
    }

    fn pedido(origen: &Path) -> Pedido<'_> {
        Pedido {
            origen,
            titulo: None,
            anterior: None,
            ancho_max: 100,
            senales: Senales::default(),
        }
    }

    #[test]
    fn reduce_una_imagen_ancha_y_la_guarda_como_png() {
        let tmp = tempfile::tempdir().unwrap();
        let historial = Historial::new(tmp.path().join("h"));
        let jpg = imagen(tmp.path(), "a.jpg", 400, 200, 10);

        let p = preparar(&historial, pedido(&jpg)).unwrap();

        assert_eq!((p.entrada.ancho, p.entrada.alto), (100, 50));
        assert!(p.entrada.png.ends_with(format!("{}.png", p.entrada.id)));
        assert_eq!(image::open(&p.entrada.png).unwrap().width(), 100);
        assert!(p.version_anterior.is_none());
    }

    #[test]
    fn no_amplia_una_imagen_pequena() {
        let tmp = tempfile::tempdir().unwrap();
        let historial = Historial::new(tmp.path().join("h"));
        let png = imagen(tmp.path(), "a.png", 40, 30, 10);

        let p = preparar(&historial, pedido(&png)).unwrap();

        assert_eq!((p.entrada.ancho, p.entrada.alto), (40, 30));
    }

    #[test]
    fn mostrar_otra_vez_el_mismo_archivo_enlaza_la_version_anterior() {
        let tmp = tempfile::tempdir().unwrap();
        let historial = Historial::new(tmp.path().join("h"));
        let ruta = imagen(tmp.path(), "captura.png", 40, 30, 10);
        let primera = preparar(&historial, pedido(&ruta)).unwrap();
        imagen(tmp.path(), "captura.png", 40, 30, 200);

        let segunda = preparar(&historial, pedido(&ruta)).unwrap();

        assert_ne!(primera.entrada.id, segunda.entrada.id);
        assert_eq!(
            segunda.entrada.anterior.as_deref(),
            Some(primera.entrada.id.as_str())
        );
        assert_eq!(segunda.version_anterior.unwrap().id, primera.entrada.id);
    }

    #[test]
    fn el_mismo_contenido_no_es_su_propia_version_anterior() {
        let tmp = tempfile::tempdir().unwrap();
        let historial = Historial::new(tmp.path().join("h"));
        let ruta = imagen(tmp.path(), "a.png", 40, 30, 10);
        preparar(&historial, pedido(&ruta)).unwrap();

        let otra_vez = preparar(&historial, pedido(&ruta)).unwrap();

        assert!(otra_vez.version_anterior.is_none());
    }

    #[test]
    fn la_anterior_explicita_se_busca_por_id_con_o_sin_numeral() {
        let tmp = tempfile::tempdir().unwrap();
        let historial = Historial::new(tmp.path().join("h"));
        let a = preparar(&historial, pedido(&imagen(tmp.path(), "a.png", 40, 30, 1))).unwrap();
        let b_ruta = imagen(tmp.path(), "b.png", 40, 30, 2);

        let b = preparar(
            &historial,
            Pedido {
                anterior: Some(format!("#{}", a.entrada.id)),
                ..pedido(&b_ruta)
            },
        )
        .unwrap();

        assert_eq!(b.entrada.anterior, Some(a.entrada.id));
    }

    #[test]
    fn marcar_recorta_sin_tocar_el_original_ni_enlazarse_consigo_misma() {
        let tmp = tempfile::tempdir().unwrap();
        let historial = Historial::new(tmp.path().join("h"));
        let ruta = imagen(tmp.path(), "a.png", 1920, 1150, 10);
        let original = std::fs::read(&ruta).unwrap();
        let marcas =
            marcar::leer(r#"[{"x": 300, "y": 113, "ancho": 108, "alto": 33, "texto": "Aquí"}]"#)
                .unwrap();
        let pedir = |marcas, completa| {
            let pedido = Pedido {
                ancho_max: ANCHO_MAX,
                senales: Senales {
                    marcas,
                    enfoque: None,
                    completa,
                },
                ..pedido(&ruta)
            };
            preparar(&historial, pedido).unwrap()
        };

        let limpia = pedir(&[], false);
        let marcada = pedir(&marcas, false);
        let entera = pedir(&marcas, true);

        assert_eq!(limpia.entrada.completa, None);
        assert_eq!(
            (marcada.entrada.ancho, marcada.entrada.completa),
            (1080, Some((1920, 1150)))
        );
        assert_eq!(
            (entera.entrada.ancho, entera.entrada.completa),
            (1920, None)
        );
        assert_ne!(limpia.entrada.id, marcada.entrada.id);
        assert_ne!(entera.entrada.id, marcada.entrada.id);
        assert!(marcada.version_anterior.is_none() && entera.version_anterior.is_none());
        assert_eq!(std::fs::read(&ruta).unwrap(), original);
    }

    #[test]
    fn errores_claros() {
        let tmp = tempfile::tempdir().unwrap();
        let historial = Historial::new(tmp.path().join("h"));
        let texto = tmp.path().join("nota.txt");
        std::fs::write(&texto, "hola").unwrap();
        let png = imagen(tmp.path(), "a.png", 4, 4, 1);

        assert!(matches!(
            preparar(&historial, pedido(&tmp.path().join("no.png"))),
            Err(Error::NoExiste(_))
        ));
        assert!(matches!(
            preparar(&historial, pedido(&texto)),
            Err(Error::NoEsImagen(..))
        ));
        assert!(matches!(
            preparar(
                &historial,
                Pedido {
                    anterior: Some("nada".into()),
                    ..pedido(&png)
                }
            ),
            Err(Error::AnteriorDesconocida(_))
        ));
    }
}
