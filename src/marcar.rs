//! Señalar lo que importa en una imagen: un recuadro con su etiqueta, y el
//! recorte de la zona con algo de contexto. La imagen original no se toca.

use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};
use image::{DynamicImage, Rgba, RgbaImage};
use serde::Deserialize;

const FUENTE: &[u8] = include_bytes!("../assets/fuente/LiberationSans-Bold.ttf");

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Color {
    #[default]
    Azul,
    Verde,
    Rojo,
}

impl Color {
    pub fn borde(self) -> &'static str {
        match self {
            Color::Azul => "#3b82f6",
            Color::Verde => "#22c55e",
            Color::Rojo => "#ef4444",
        }
    }

    /// Más oscuro que el borde, para que el texto blanco se lea.
    pub fn fondo(self) -> &'static str {
        match self {
            Color::Azul => "#1d4ed8",
            Color::Verde => "#15803d",
            Color::Rojo => "#b91c1c",
        }
    }
}

fn rgba(hex: &str) -> Rgba<u8> {
    let n = u32::from_str_radix(&hex[1..], 16).unwrap_or(0);
    Rgba([(n >> 16) as u8, (n >> 8) as u8, n as u8, 255])
}

/// Un rectángulo en píxeles de la imagen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Zona {
    pub x: u32,
    pub y: u32,
    pub ancho: u32,
    pub alto: u32,
}

impl Zona {
    fn derecha(self) -> u32 {
        self.x + self.ancho
    }

    fn abajo(self) -> u32 {
        self.y + self.alto
    }

    fn unir(self, otra: Zona) -> Zona {
        let (x, y) = (self.x.min(otra.x), self.y.min(otra.y));
        Zona {
            x,
            y,
            ancho: self.derecha().max(otra.derecha()) - x,
            alto: self.abajo().max(otra.abajo()) - y,
        }
    }
}

/// Lo que hay que dejar a la vista, y cuántos píxeles de la imagen mide uno de
/// la página (2 en una captura de móvil).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Enfoque {
    pub zona: Zona,
    pub escala: f32,
}

/// `{"x": 300, "y": 113, "ancho": 108, "alto": 33, "color": "rojo", "texto": "..."}`
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Marca {
    pub x: f64,
    pub y: f64,
    pub ancho: f64,
    pub alto: f64,
    #[serde(default)]
    pub color: Color,
    #[serde(default)]
    pub texto: Option<String>,
}

pub fn leer(json: &str) -> Result<Vec<Marca>, String> {
    serde_json::from_str(json).map_err(|e| format!("las marcas no son válidas: {e}"))
}

/// Dibuja las marcas sobre la imagen y dice qué zona ocupan, con sus etiquetas.
pub fn marcar(imagen: &mut DynamicImage, marcas: &[Marca]) -> Result<Option<Enfoque>, String> {
    if marcas.is_empty() {
        return Ok(None);
    }
    let mut lienzo = imagen.to_rgba8();
    let escala = (lienzo.width() as f32 / 1600.0).clamp(1.0, 3.0);
    let cajas = marcas
        .iter()
        .map(|m| caja(m, lienzo.dimensions(), escala))
        .collect::<Result<Vec<_>, _>>()?;

    for (marca, caja) in marcas.iter().zip(&cajas) {
        borde(
            &mut lienzo,
            *caja,
            (3.0 * escala).round() as u32,
            rgba(marca.color.borde()),
        );
    }
    // Las etiquetas al final, para que ningún recuadro las cruce.
    let mut zona = cajas.iter().copied().reduce(Zona::unir);
    for (marca, caja) in marcas.iter().zip(&cajas) {
        let texto = marca.texto.as_deref().map(str::trim).unwrap_or_default();
        if !texto.is_empty() {
            let puesta = etiqueta(&mut lienzo, *caja, texto, marca.color, escala)?;
            zona = zona.map(|z| z.unir(puesta));
        }
    }
    *imagen = DynamicImage::ImageRgba8(lienzo);
    Ok(zona.map(|zona| Enfoque { zona, escala }))
}

/// El recuadro de una marca: con algo de aire y sin salirse de la imagen.
fn caja(m: &Marca, (ancho, alto): (u32, u32), escala: f32) -> Result<Zona, String> {
    let aire = f64::from(6.0 * escala);
    let dentro = |v: f64, max: u32| v.clamp(0.0, f64::from(max)).round() as u32;
    let (x, y) = (dentro(m.x - aire, ancho), dentro(m.y - aire, alto));
    let (dx, dy) = (
        dentro(m.x + m.ancho + aire, ancho),
        dentro(m.y + m.alto + aire, alto),
    );
    let fuera = m.x >= f64::from(ancho)
        || m.y >= f64::from(alto)
        || m.x + m.ancho <= 0.0
        || m.y + m.alto <= 0.0;
    if !(m.ancho > 0.0 && m.alto > 0.0) || fuera || dx <= x || dy <= y {
        return Err(format!(
            "la marca en x={}, y={} ({}×{}) no cae dentro de la imagen, que mide {ancho}×{alto}",
            m.x, m.y, m.ancho, m.alto
        ));
    }
    Ok(Zona {
        x,
        y,
        ancho: dx - x,
        alto: dy - y,
    })
}

fn rellenar(lienzo: &mut RgbaImage, z: Zona, color: Rgba<u8>) {
    for y in z.y..z.abajo().min(lienzo.height()) {
        for x in z.x..z.derecha().min(lienzo.width()) {
            lienzo.put_pixel(x, y, color);
        }
    }
}

fn borde(lienzo: &mut RgbaImage, z: Zona, grosor: u32, color: Rgba<u8>) {
    let (gx, gy) = (grosor.min(z.ancho), grosor.min(z.alto));
    for lado in [
        Zona { alto: gy, ..z },
        Zona {
            y: z.abajo() - gy,
            alto: gy,
            ..z
        },
        Zona { ancho: gx, ..z },
        Zona {
            x: z.derecha() - gx,
            ancho: gx,
            ..z
        },
    ] {
        rellenar(lienzo, lado, color);
    }
}

/// Cuánto hay dibujado en una zona: los cambios bruscos entre píxeles vecinos.
fn contenido(lienzo: &RgbaImage, z: Zona) -> usize {
    let brillo = |x, y| {
        let p = lienzo.get_pixel(x, y).0;
        i32::from(p[0]) + i32::from(p[1]) + i32::from(p[2])
    };
    (z.y..z.abajo())
        .flat_map(|y| (z.x + 1..z.derecha()).map(move |x| (x, y)))
        .filter(|&(x, y)| (brillo(x, y) - brillo(x - 1, y)).abs() > 120)
        .count()
}

/// El texto sobre una franja de color, encima del recuadro o debajo.
fn etiqueta(
    lienzo: &mut RgbaImage,
    caja: Zona,
    texto: &str,
    color: Color,
    escala: f32,
) -> Result<Zona, String> {
    let fuente = FontRef::try_from_slice(FUENTE).map_err(|e| e.to_string())?;
    let letra = fuente.as_scaled(PxScale::from(17.0 * escala));
    let (margen_x, margen_y) = (7.0 * escala, 3.0 * escala);

    let mut glifos = Vec::new();
    let mut x = margen_x;
    let mut previo = None;
    for c in texto.chars() {
        let id = letra.glyph_id(c);
        if let Some(p) = previo {
            x += letra.kern(p, id);
        }
        glifos.push(id.with_scale_and_position(letra.scale(), point(x, margen_y + letra.ascent())));
        x += letra.h_advance(id);
        previo = Some(id);
    }

    let (ancho_total, alto_total) = lienzo.dimensions();
    let ancho = ((x + margen_x).ceil() as u32).min(ancho_total);
    let alto = ((letra.height() + 2.0 * margen_y).ceil() as u32).min(alto_total);
    let en = |y| Zona {
        x: caja.x.min(ancho_total - ancho),
        y,
        ancho,
        alto,
    };
    let arriba = (caja.y >= alto).then(|| en(caja.y - alto));
    let abajo = (caja.abajo() + alto <= alto_total).then(|| en(caja.abajo()));
    let franja = match (arriba, abajo) {
        // Debajo solo si encima taparía algo y ahí bastante menos.
        (Some(a), Some(b)) if contenido(lienzo, b) * 2 < contenido(lienzo, a) => b,
        (Some(a), _) => a,
        (None, Some(b)) => b,
        (None, None) => en(caja.abajo().min(alto_total - alto)),
    };
    rellenar(lienzo, franja, rgba(color.fondo()));

    for glifo in glifos {
        let Some(contorno) = fuente.outline_glyph(glifo) else {
            continue;
        };
        let origen = contorno.px_bounds().min;
        contorno.draw(|gx, gy, tinta| {
            let px = franja.x as i64 + origen.x as i64 + i64::from(gx);
            let py = franja.y as i64 + origen.y as i64 + i64::from(gy);
            let cabe = px >= 0
                && py >= 0
                && px < i64::from(franja.derecha())
                && py < i64::from(franja.abajo());
            if cabe {
                let pixel = lienzo.get_pixel_mut(px as u32, py as u32);
                for canal in &mut pixel.0[..3] {
                    *canal = (f32::from(*canal) * (1.0 - tinta) + 255.0 * tinta) as u8;
                }
            }
        });
    }
    Ok(franja)
}

/// Contexto alrededor de lo señalado, y lo mínimo que mide un recorte, en
/// píxeles de la página.
const CONTEXTO: (f32, f32) = (120.0, 70.0);
const MINIMO: (f32, f32) = (900.0, 340.0);
const AIRE: f32 = 30.0;

/// Qué parte de la imagen se enseña; `None` si recortar casi no quita nada.
pub fn recorte(enfoque: Enfoque, (ancho, alto): (u32, u32)) -> Option<Zona> {
    let Enfoque { zona, escala } = enfoque;
    let eje = |inicio: u32, largo: u32, contexto: f32, minimo: f32, total: u32| {
        let pedido = (largo as f32 + 2.0 * contexto * escala).max(minimo * escala);
        let largo_final = (pedido.round() as u32).min(total);
        let centro = inicio + largo / 2;
        let ultimo = total - largo_final;
        let desde = centro.saturating_sub(largo_final / 2).min(ultimo);
        // Cerca de un borde se arrima a él, si lo señalado sigue cabiendo con
        // aire: así no quedan textos cortados por la mitad.
        let aire = (AIRE * escala).round() as u32;
        let cerca = largo_final / 4;
        let desde = if desde <= cerca && inicio + largo + aire <= largo_final {
            0
        } else if ultimo - desde <= cerca && inicio >= ultimo + aire {
            ultimo
        } else {
            desde
        };
        (desde, largo_final)
    };
    let (x, w) = eje(zona.x, zona.ancho, CONTEXTO.0, MINIMO.0, ancho);
    let (y, h) = eje(zona.y, zona.alto, CONTEXTO.1, MINIMO.1, alto);
    let queda = (f64::from(w) * f64::from(h)) / (f64::from(ancho) * f64::from(alto));
    (queda < 0.85).then_some(Zona {
        x,
        y,
        ancho: w,
        alto: h,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blanca(ancho: u32, alto: u32) -> DynamicImage {
        DynamicImage::ImageRgba8(RgbaImage::from_pixel(ancho, alto, Rgba([255; 4])))
    }

    fn marca(x: f64, y: f64, texto: Option<&str>) -> Marca {
        Marca {
            x,
            y,
            ancho: 100.0,
            alto: 30.0,
            color: Color::Rojo,
            texto: texto.map(String::from),
        }
    }

    #[test]
    fn el_recuadro_rodea_la_marca_sin_taparla() {
        let mut img = blanca(1600, 900);
        marcar(&mut img, &[marca(300.0, 200.0, None)]).unwrap();
        let img = img.to_rgba8();
        assert_eq!(*img.get_pixel(294, 210), rgba(Color::Rojo.borde()));
        assert_eq!(*img.get_pixel(350, 215), Rgba([255; 4]));
        assert_eq!(*img.get_pixel(280, 210), Rgba([255; 4]));
    }

    #[test]
    fn la_etiqueta_va_encima_y_si_no_cabe_debajo() {
        let mut img = blanca(1600, 900);
        let e = marcar(&mut img, &[marca(300.0, 200.0, Some("Botón"))])
            .unwrap()
            .unwrap();
        assert!(e.zona.y < 194);
        let e = marcar(&mut img, &[marca(300.0, 2.0, Some("Botón"))])
            .unwrap()
            .unwrap();
        assert_eq!(e.zona.y, 0);
        assert!(e.zona.abajo() > 38);
    }

    #[test]
    fn la_etiqueta_no_tapa_lo_que_hay_encima_si_debajo_esta_libre() {
        let mut img = blanca(1600, 900);
        let DynamicImage::ImageRgba8(lienzo) = &mut img else {
            unreachable!()
        };
        for x in (300..400).step_by(4) {
            rellenar(
                lienzo,
                Zona {
                    x,
                    y: 175,
                    ancho: 2,
                    alto: 12,
                },
                Rgba([0, 0, 0, 255]),
            );
        }
        let e = marcar(&mut img, &[marca(300.0, 200.0, Some("Botón"))])
            .unwrap()
            .unwrap();
        assert_eq!(e.zona.y, 194);
        assert!(e.zona.abajo() > 236);
    }

    #[test]
    fn una_etiqueta_junto_al_borde_no_se_sale() {
        let mut img = blanca(400, 300);
        let e = marcar(
            &mut img,
            &[marca(350.0, 200.0, Some("Este texto es más largo"))],
        )
        .unwrap()
        .unwrap();
        assert!(e.zona.derecha() <= 400);
        // Más ancha que la imagen: se corta, pero no falla.
        marcar(&mut img, &[marca(10.0, 100.0, Some(&"largo ".repeat(40)))]).unwrap();
    }

    #[test]
    fn una_marca_fuera_de_la_imagen_se_explica() {
        let error = marcar(&mut blanca(800, 600), &[marca(900.0, 10.0, None)]).unwrap_err();
        assert!(error.contains("800×600"), "{error}");
        let nula = Marca {
            ancho: 0.0,
            ..marca(10.0, 10.0, None)
        };
        assert!(marcar(&mut blanca(800, 600), &[nula]).is_err());
    }

    fn enfoque(x: u32, y: u32, ancho: u32, alto: u32) -> Enfoque {
        Enfoque {
            zona: Zona { x, y, ancho, alto },
            escala: 1.0,
        }
    }

    #[test]
    fn recorta_con_contexto_y_se_pega_al_borde() {
        let r = recorte(enfoque(300, 113, 108, 33), (1920, 1150)).unwrap();
        assert_eq!((r.x, r.y, r.ancho, r.alto), (0, 0, 900, 340));
        // Dos marcas de 293 a 1020: empezaría en 116, y se arrima al borde.
        let dos = Enfoque {
            escala: 1.2,
            ..enfoque(293, 19, 727, 134)
        };
        assert_eq!(recorte(dos, (1920, 1150)).unwrap().x, 0);
        let r = recorte(enfoque(1800, 1100, 100, 40), (1920, 1150)).unwrap();
        assert_eq!((r.derecha(), r.abajo()), (1920, 1150));
    }

    #[test]
    fn no_recorta_si_lo_senalado_ocupa_casi_todo() {
        assert_eq!(recorte(enfoque(0, 0, 1800, 1100), (1920, 1150)), None);
        assert_eq!(recorte(enfoque(10, 10, 50, 50), (600, 300)), None);
    }

    #[test]
    fn lee_marcas_y_rechaza_lo_que_no_conoce() {
        let m =
            leer(r#"[{"x": 1, "y": 2, "ancho": 3, "alto": 4, "texto": "ya no aparece"}]"#).unwrap();
        assert_eq!(m[0].color, Color::Azul);
        assert!(leer(r#"[{"x": 1, "y": 2, "w": 3, "h": 4}]"#).is_err());
    }
}
