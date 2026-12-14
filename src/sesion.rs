//! Sesiones iniciadas sin navegador, para capturar páginas que piden login.
//!
//! Odoo inicia sesión por JSON-RPC (`/web/session/authenticate`) y devuelve la
//! cookie `session_id`; con ella el Chromium de las capturas entra ya dentro.
//! Pensado SOLO para entornos locales de desarrollo (admin/admin y similares):
//! el usuario y la clave se guardan para renovar la sesión cuando caduca, en un
//! archivo que solo lee la persona (permisos 600). Nunca credenciales reales.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::net::{IpAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Sesion {
    /// `http://host:puerto`, sin ruta: a qué páginas aplica.
    pub origen: String,
    pub db: String,
    pub usuario: String,
    pub clave: String,
    pub cookie: String,
    pub valor: String,
}

#[derive(Debug)]
pub enum Error {
    Red(String),
    Odoo(String),
    VariasBases(Vec<String>),
    Io(std::io::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Red(e) => write!(f, "no pude hablar con Odoo: {e}"),
            Error::Odoo(e) => write!(f, "Odoo rechazó el inicio de sesión: {e}"),
            Error::VariasBases(bases) => write!(
                f,
                "hay varias bases de datos ({}); indica cuál con --db",
                bases.join(", ")
            ),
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

/// `http://localhost:8069/odoo/action-1` → `http://localhost:8069`.
pub fn origen_de(url: &str) -> String {
    let (esquema, resto) = url.split_once("://").unwrap_or(("http", url));
    let host = resto.split(['/', '?', '#']).next().unwrap_or(resto);
    format!("{esquema}://{host}")
}

/// Si la página está en esta máquina o en una red privada. Las credenciales de
/// desarrollo solo se prueban solas ahí, nunca en un servidor público.
pub fn es_local(url: &str) -> bool {
    let origen = origen_de(url);
    let sin_esquema = origen.split_once("://").map_or(origen.as_str(), |(_, r)| r);
    let host = sin_esquema.rsplit('@').next().unwrap_or(sin_esquema);
    // Con puerto o sin él ("localhost:8069", "[::1]", "odoo.lan").
    let direcciones = host
        .to_socket_addrs()
        .or_else(|_| format!("{host}:80").to_socket_addrs());
    let Ok(direcciones) = direcciones else {
        return false;
    };
    let ips: Vec<IpAddr> = direcciones.map(|d| d.ip()).collect();
    !ips.is_empty() && ips.into_iter().all(es_privada)
}

fn es_privada(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            // 100.64.0.0/10 es el rango de Tailscale.
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || (a == 100 && (64..128).contains(&b))
        }
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unique_local() || v6.is_unicast_link_local(),
    }
}

pub struct Almacen {
    archivo: PathBuf,
}

impl Almacen {
    pub fn new(carpeta: &Path) -> Self {
        Self {
            archivo: carpeta.join("sesiones.json"),
        }
    }

    fn leer(&self) -> BTreeMap<String, Sesion> {
        std::fs::read_to_string(&self.archivo)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    /// La sesión guardada para la página `url`, si la hay.
    ///
    /// Todos los proyectos usan localhost:8069 de uno en uno, cada uno con su
    /// base y a veces su clave: se guarda una sesión por host y base, y se
    /// elige la de la base que el servidor tiene ahora.
    pub fn para(&self, url: &str) -> Option<Sesion> {
        let origen = origen_de(url);
        let del_host: Vec<Sesion> = self
            .leer()
            .into_values()
            .filter(|s| s.origen == origen)
            .collect();
        if del_host.is_empty() {
            return None;
        }
        elegir(del_host, bases(&origen).ok().as_deref())
    }

    pub fn guardar(&self, sesion: &Sesion) -> std::io::Result<()> {
        let mut todas = self.leer();
        // Las de antes se guardaban solo por host: pasan a host y base.
        if let Some(vieja) = todas.remove(&sesion.origen) {
            todas
                .entry(format!("{}|{}", vieja.origen, vieja.db))
                .or_insert(vieja);
        }
        todas.insert(format!("{}|{}", sesion.origen, sesion.db), sesion.clone());
        if let Some(padre) = self.archivo.parent() {
            std::fs::create_dir_all(padre)?;
        }
        let texto = serde_json::to_string_pretty(&todas).map_err(std::io::Error::other)?;
        escribir_privado(&self.archivo, &texto)
    }
}

/// De las sesiones de un host, la de una base que el servidor tiene ahora; sin
/// lista de bases (oculta o caída), la única que haya.
fn elegir(del_host: Vec<Sesion>, actuales: Option<&[String]>) -> Option<Sesion> {
    match actuales {
        Some(bases) => del_host.into_iter().find(|s| bases.contains(&s.db)),
        None if del_host.len() == 1 => del_host.into_iter().next(),
        None => None,
    }
}

#[cfg(unix)]
fn escribir_privado(ruta: &Path, texto: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut archivo = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(ruta)?;
    archivo.write_all(texto.as_bytes())?;
    // Un archivo que ya existía conserva sus permisos: se fuerzan.
    std::fs::set_permissions(ruta, std::os::unix::fs::PermissionsExt::from_mode(0o600))
}

fn rpc(url: &str, params: Value) -> Result<(Value, Option<String>), Error> {
    let cuerpo = json!({ "jsonrpc": "2.0", "method": "call", "params": params });
    let mut respuesta = ureq::post(url)
        .send_json(&cuerpo)
        .map_err(|e| Error::Red(e.to_string()))?;
    let cookie = respuesta
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(|v| v.strip_prefix("session_id="))
        .map(|v| v.split(';').next().unwrap_or(v).to_string());
    let valor: Value = respuesta
        .body_mut()
        .read_json()
        .map_err(|e| Error::Red(e.to_string()))?;
    if let Some(error) = valor.get("error") {
        let mensaje = error
            .pointer("/data/message")
            .or_else(|| error.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("error desconocido");
        return Err(Error::Odoo(mensaje.to_string()));
    }
    Ok((valor["result"].clone(), cookie))
}

/// Si en `url` responde un Odoo (pregunta su versión, sin navegador).
pub fn es_odoo(url: &str) -> bool {
    rpc(
        &format!("{}/web/webclient/version_info", origen_de(url)),
        json!({}),
    )
    .map(|(v, _)| v.get("server_version").is_some())
    .unwrap_or(false)
}

/// Las bases de datos que el servidor deja ver.
fn bases(origen: &str) -> Result<Vec<String>, Error> {
    let (lista, _) = rpc(&format!("{origen}/web/database/list"), json!({}))?;
    Ok(lista
        .as_array()
        .map(|v| {
            v.iter()
                .filter_map(|b| b.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default())
}

/// La base de datos si el servidor tiene una sola.
fn unica_base(origen: &str) -> Result<String, Error> {
    let bases = bases(origen)?;
    match bases.as_slice() {
        [una] => Ok(una.clone()),
        [] => Err(Error::Odoo(
            "no hay bases de datos visibles; indica --db".into(),
        )),
        _ => Err(Error::VariasBases(bases)),
    }
}

/// Inicia sesión en Odoo sin navegador y devuelve la sesión lista para guardar.
pub fn login_odoo(
    url: &str,
    db: Option<&str>,
    usuario: &str,
    clave: &str,
) -> Result<Sesion, Error> {
    let origen = origen_de(url);
    let db = match db {
        Some(db) => db.to_string(),
        None => unica_base(&origen)?,
    };
    let (resultado, cookie) = rpc(
        &format!("{origen}/web/session/authenticate"),
        json!({ "db": db, "login": usuario, "password": clave }),
    )?;
    if resultado.get("uid").and_then(Value::as_u64).is_none() {
        return Err(Error::Odoo("usuario o clave incorrectos".into()));
    }
    let valor = cookie.ok_or_else(|| Error::Odoo("no devolvió la cookie session_id".into()))?;
    Ok(Sesion {
        origen,
        db,
        usuario: usuario.to_string(),
        clave: clave.to_string(),
        cookie: "session_id".into(),
        valor,
    })
}

/// La misma sesión con una cookie nueva (la anterior caducó).
pub fn renovar(sesion: &Sesion) -> Result<Sesion, Error> {
    login_odoo(
        &sesion.origen,
        Some(&sesion.db),
        &sesion.usuario,
        &sesion.clave,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_es_local_esta_maquina_o_una_red_privada() {
        for local in [
            "http://localhost:8069/odoo",
            "http://127.0.0.1",
            "http://[::1]:8069",
            "http://192.168.1.20:8069",
            "http://10.0.0.5",
            "http://172.17.0.2:8069",
            "http://100.100.1.2",
        ] {
            assert!(es_local(local), "{local}");
        }
        for publico in [
            "https://8.8.8.8/web",
            "http://172.32.0.1",
            "http://100.128.0.1",
            "http://localhost@8.8.8.8",
            "http://[2001:4860:4860::8888]",
        ] {
            assert!(!es_local(publico), "{publico}");
        }
    }

    #[test]
    fn el_origen_ignora_ruta_consulta_y_ancla() {
        assert_eq!(
            origen_de("http://localhost:8069/odoo/action-1?x=1#y"),
            "http://localhost:8069"
        );
        assert_eq!(origen_de("https://a.torre"), "https://a.torre");
        assert_eq!(origen_de("localhost:8069/web"), "http://localhost:8069");
    }

    fn sesion(db: &str, clave: &str) -> Sesion {
        Sesion {
            origen: "http://localhost:8069".into(),
            db: db.into(),
            usuario: "admin".into(),
            clave: clave.into(),
            cookie: "session_id".into(),
            valor: "abc".into(),
        }
    }

    #[test]
    fn elige_la_sesion_de_la_base_que_esta_arriba() {
        let dos = vec![
            sesion("cliente_local", "admin"),
            sesion("odoo_local", "otra"),
        ];
        let arriba = ["odoo_local".to_string()];
        assert_eq!(elegir(dos.clone(), Some(&arriba)).unwrap().clave, "otra");
        assert!(elegir(dos.clone(), Some(&["nueva".to_string()])).is_none());
        assert!(elegir(dos, None).is_none());
        assert_eq!(elegir(vec![sesion("x", "y")], None).unwrap().db, "x");
    }

    #[test]
    fn guarda_una_sesion_por_host_y_base_con_permisos_600() {
        let tmp = tempfile::tempdir().unwrap();
        let almacen = Almacen::new(tmp.path());
        almacen.guardar(&sesion("cliente_local", "admin")).unwrap();
        almacen.guardar(&sesion("odoo_local", "otra")).unwrap();
        almacen.guardar(&sesion("odoo_local", "otra2")).unwrap();

        let todas = almacen.leer();
        assert_eq!(todas.len(), 2);
        assert_eq!(todas["http://localhost:8069|odoo_local"].clave, "otra2");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let modo = std::fs::metadata(tmp.path().join("sesiones.json"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(modo & 0o777, 0o600);
        }
    }
}
