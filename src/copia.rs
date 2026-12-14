//! `vitrina copia`: una copia desechable de un Odoo que corre en Docker, para
//! grabar una demostración sin tocar la base de trabajo.
//!
//! `subir` mira cómo está hecho el contenedor de Odoo y levanta otro igual con
//! su propia base y su propio filestore; el código se monta de solo lectura.
//! Solo se abre en este equipo, con los correos y las tareas programadas
//! apagados y la clave `admin` para todos los usuarios. `bajar` lo borra todo.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const CONTENEDOR: &str = "vitrina-copia";
const BASE: &str = "vitrina_copia";
const VOLUMEN: &str = "vitrina_copia_datos";
const CLAVE: &str = "admin";
const PROYECTO: &str = "com.docker.compose.project";

pub struct Opciones {
    pub web: String,
    pub base: String,
    pub contenedor_bd: Option<String>,
    pub puerto: u16,
    pub montar: Vec<String>,
    pub actualizar: Option<String>,
}

#[derive(Serialize)]
pub struct Lista {
    pub url: String,
    pub base: &'static str,
    pub clave: &'static str,
    /// El usuario con el que entran las capturas si no se pide otro.
    pub admin: String,
    /// Usuarios internos activos, con su nombre: con cuál grabar cada escena.
    pub usuarios: Vec<String>,
}

/// Lo necesario para deshacer: se guarda antes de crear nada.
#[derive(Serialize, Deserialize)]
struct Estado {
    bd: String,
    usuario_bd: String,
    /// La base de datos estaba apagada y la encendimos nosotros.
    encendida: bool,
}

pub fn subir(carpeta: &Path, o: &Opciones) -> Result<Lista, String> {
    let archivo = carpeta.join("copia.json");
    if archivo.exists() {
        return Err("ya hay una copia; bórrala antes con `vitrina copia bajar`".into());
    }
    if !o
        .base
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c))
        || o.base == BASE
    {
        return Err(format!("«{}» no es un nombre de base válido", o.base));
    }
    let web = inspeccionar(&o.web)?;
    let conf = leer_conf(&web, &o.web)?;
    let usuario_bd = valor_conf(&conf, "db_user").unwrap_or_else(|| "odoo".into());
    let bd = match &o.contenedor_bd {
        Some(nombre) => nombre.clone(),
        None => buscar_bd(&web)?,
    };
    let encendida = inspeccionar(&bd)?["State"]["Running"] != true;

    let estado = Estado {
        bd,
        usuario_bd,
        encendida,
    };
    std::fs::create_dir_all(carpeta).map_err(|e| e.to_string())?;
    let json = serde_json::to_string(&estado).map_err(|e| e.to_string())?;
    std::fs::write(&archivo, json).map_err(|e| e.to_string())?;

    crear(carpeta, o, &web, &conf, &estado).map_err(|e| match bajar(carpeta) {
        Ok(()) => format!("{e} (borré lo que alcancé a crear)"),
        Err(otro) => format!("{e}; además, al limpiar: {otro}"),
    })
}

pub fn bajar(carpeta: &Path) -> Result<(), String> {
    let archivo = carpeta.join("copia.json");
    let texto = std::fs::read_to_string(&archivo).map_err(|_| "no hay ninguna copia arriba")?;
    let estado: Estado = serde_json::from_str(&texto).map_err(|e| e.to_string())?;
    // Los nombres son solo nuestros: `-f` no falla si algo no llegó a crearse.
    docker(&["rm", "-f", CONTENEDOR])?;
    docker(&["volume", "rm", "-f", VOLUMEN])?;
    if inspeccionar(&estado.bd)?["State"]["Running"] == true {
        sql(
            &estado,
            "postgres",
            &format!("DROP DATABASE IF EXISTS {BASE}"),
        )?;
        if estado.encendida {
            docker(&["stop", &estado.bd])?;
        }
    } else if estado.encendida {
        // La apagaron por fuera: se enciende solo para borrar la base.
        encender(&estado)?;
        sql(
            &estado,
            "postgres",
            &format!("DROP DATABASE IF EXISTS {BASE}"),
        )?;
        docker(&["stop", &estado.bd])?;
    } else {
        return Err(format!(
            "{} está apagado y no pude borrar la base {BASE}; enciéndelo y repite",
            estado.bd
        ));
    }
    let _ = std::fs::remove_file(carpeta.join("copia.conf"));
    std::fs::remove_file(&archivo).map_err(|e| e.to_string())
}

fn crear(
    carpeta: &Path,
    o: &Opciones,
    web: &Value,
    conf: &str,
    estado: &Estado,
) -> Result<Lista, String> {
    if !docker(&["ps", "-aq", "--filter", &format!("name=^{CONTENEDOR}$")])?.is_empty() {
        return Err(format!("ya existe un contenedor {CONTENEDOR}"));
    }
    encender(estado)?;
    clonar_base(estado, &o.base)?;
    let preparar = format!(
        "UPDATE ir_cron SET active = false; \
         UPDATE ir_mail_server SET active = false; \
         DO $$ BEGIN \
           IF to_regclass('fetchmail_server') IS NOT NULL THEN \
             UPDATE fetchmail_server SET active = false; END IF; \
           IF EXISTS (SELECT 1 FROM information_schema.columns \
                      WHERE table_name = 'res_users' AND column_name = 'totp_secret') THEN \
             UPDATE res_users SET totp_secret = NULL; END IF; \
         END $$; \
         UPDATE res_users SET password = '{CLAVE}' WHERE active"
    );
    sql(estado, BASE, &preparar)?;

    let imagen = texto(&web["Config"]["Image"])?;
    let datos = valor_conf(conf, "data_dir").unwrap_or_else(|| "/var/lib/odoo".into());
    let montajes = montajes(web, &o.montar)?;
    let (raiz, resto): (Vec<_>, Vec<_>) = montajes
        .into_iter()
        .partition(|m| Path::new(&datos).starts_with(&m.destino));
    docker(&["volume", "create", VOLUMEN])?;
    let destino_datos = raiz.first().map_or(datos.as_str(), |m| m.destino.as_str());
    copiar_filestore(&imagen, &o.base, &datos, raiz.first())?;

    let ruta_conf = carpeta.join("copia.conf");
    std::fs::write(&ruta_conf, conf_de_copia(conf)).map_err(|e| e.to_string())?;

    let mut args: Vec<String> = ["run", "-d", "--name", CONTENEDOR, "--network"]
        .map(String::from)
        .to_vec();
    args.push(red(web)?);
    args.extend(["-p".into(), format!("127.0.0.1:{}:8069", o.puerto)]);
    args.extend(["-v".into(), format!("{VOLUMEN}:{destino_datos}")]);
    let en_conf = ruta_del_conf(web);
    for m in resto.iter().filter(|m| m.destino != en_conf) {
        args.extend(["-v".into(), format!("{}:{}:ro", m.origen, m.destino)]);
    }
    args.extend(["-v".into(), format!("{}:{en_conf}:ro", ruta_conf.display())]);
    // Los valores van por el entorno de docker, no por la línea de comandos.
    let entorno = entorno(web);
    for (nombre, _) in &entorno {
        args.extend(["-e".into(), nombre.clone()]);
    }
    args.push(imagen);
    args.extend(["odoo".into(), format!("--config={en_conf}")]);
    if let Some(modulos) = &o.actualizar {
        args.extend(["-u".into(), modulos.clone()]);
    }
    correr(Command::new("docker").args(&args).envs(entorno))?;

    let url = format!("localhost:{}", o.puerto);
    let limite = if o.actualizar.is_some() { 600 } else { 120 };
    esperar_odoo(&url, Duration::from_secs(limite))?;
    let usuarios = sql(
        estado,
        BASE,
        "SELECT u.login || ' (' || p.name || ')' FROM res_users u \
         JOIN res_partner p ON p.id = u.partner_id \
         WHERE u.active AND NOT u.share AND u.id > 1 ORDER BY u.id LIMIT 40",
    )?;
    let admin = sql(
        estado,
        BASE,
        "SELECT login FROM res_users WHERE active AND NOT share AND id > 1 ORDER BY id LIMIT 1",
    )?;
    Ok(Lista {
        url,
        base: BASE,
        clave: CLAVE,
        admin,
        usuarios: usuarios.lines().map(String::from).collect(),
    })
}

/// Como plantilla es inmediato, pero exige que nadie use la base; si Odoo está
/// arriba, se copia con pg_dump, que no lo interrumpe.
fn clonar_base(estado: &Estado, base: &str) -> Result<(), String> {
    let plantilla = format!("CREATE DATABASE {BASE} TEMPLATE \"{base}\"");
    let Err(e) = sql(estado, "postgres", &plantilla) else {
        return Ok(());
    };
    if !e.contains("being accessed by other users") {
        return Err(e);
    }
    sql(
        estado,
        "postgres",
        &format!("CREATE DATABASE {BASE} TEMPLATE template0"),
    )?;
    let u = &estado.usuario_bd;
    let tuberia = "set -e; pg_dump -U \"$1\" -d \"$2\" -Fc -f /tmp/vitrina.dump; \
                   pg_restore -U \"$1\" -d \"$3\" --no-owner -j 4 /tmp/vitrina.dump || r=$?; \
                   rm -f /tmp/vitrina.dump; exit ${r:-0}";
    let hecho = docker(&["exec", &estado.bd, "sh", "-c", tuberia, "sh", u, base, BASE]);
    match hecho {
        // Objetos sueltos que no se pueden recrear (una extensión desinstalada):
        // los datos sí quedaron. Si faltara algo de verdad, Odoo no arranca.
        Err(e) if !e.contains("errors ignored on restore") => Err(e),
        _ => Ok(()),
    }
}

fn copiar_filestore(
    imagen: &str,
    base: &str,
    datos: &str,
    origen: Option<&Montaje>,
) -> Result<(), String> {
    let Some(m) = origen else { return Ok(()) };
    // La misma ruta relativa dentro del volumen nuevo, con el mismo dueño.
    let guion = "set -e; rel=${1#\"$2\"}; rel=${rel#/}; de=/original/$rel/filestore/$3; \
                 a=/nuevo/$rel/filestore; mkdir -p \"$a\"; \
                 [ -d \"$de\" ] && cp -r \"$de\" \"$a/$4\"; \
                 chown -R \"$(stat -c %u:%g /original)\" /nuevo";
    let de = format!("{}:/original:ro", m.origen);
    let a = format!("{VOLUMEN}:/nuevo");
    docker(&[
        "run",
        "--rm",
        "--user",
        "root",
        "-v",
        &de,
        "-v",
        &a,
        "--entrypoint",
        "sh",
        imagen,
        "-c",
        guion,
        "sh",
        datos.trim_end_matches('/'),
        &m.destino,
        base,
        BASE,
    ])
    .map(|_| ())
}

struct Montaje {
    origen: String,
    destino: String,
}

/// Los montajes del original, con los de `--montar` encima del mismo destino.
fn montajes(web: &Value, extra: &[String]) -> Result<Vec<Montaje>, String> {
    let mut lista: Vec<Montaje> = web["Mounts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let origen = if m["Type"] == "volume" {
                &m["Name"]
            } else {
                &m["Source"]
            };
            Some(Montaje {
                origen: origen.as_str()?.into(),
                destino: m["Destination"].as_str()?.into(),
            })
        })
        .collect();
    for par in extra {
        let (origen, destino) = par
            .split_once(':')
            .ok_or_else(|| format!("--montar va como carpeta:destino, no «{par}»"))?;
        let origen = PathBuf::from(origen)
            .canonicalize()
            .map_err(|e| format!("{origen}: {e}"))?;
        lista.retain(|m| m.destino != destino);
        lista.push(Montaje {
            origen: origen.display().to_string(),
            destino: destino.into(),
        });
    }
    Ok(lista)
}

fn ruta_del_conf(web: &Value) -> String {
    let args = web["Args"].as_array().into_iter().flatten();
    let de_args = args
        .filter_map(Value::as_str)
        .find_map(|a| a.strip_prefix("--config=").map(String::from));
    let de_entorno = || entorno(web).into_iter().find(|(n, _)| n == "ODOO_RC");
    de_args
        .or_else(|| de_entorno().map(|(_, v)| v))
        .unwrap_or_else(|| "/etc/odoo/odoo.conf".into())
}

fn leer_conf(web: &Value, nombre: &str) -> Result<String, String> {
    let ruta = ruta_del_conf(web);
    let montado = web["Mounts"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(|m| {
            let dentro = Path::new(&ruta)
                .strip_prefix(m["Destination"].as_str()?)
                .ok()?;
            let origen = Path::new(m["Source"].as_str()?);
            Some(if dentro.as_os_str().is_empty() {
                origen.to_path_buf()
            } else {
                origen.join(dentro)
            })
        });
    if let Some(Ok(texto)) = montado.map(std::fs::read_to_string) {
        return Ok(texto);
    }
    let temporal = tempfile::tempdir().map_err(|e| e.to_string())?;
    let copia = temporal.path().join("odoo.conf");
    docker(&[
        "cp",
        &format!("{nombre}:{ruta}"),
        &copia.display().to_string(),
    ])
    .map_err(|e| format!("no pude leer {ruta} de {nombre}: {e}"))?;
    std::fs::read_to_string(&copia).map_err(|e| e.to_string())
}

fn valor_conf(conf: &str, clave: &str) -> Option<String> {
    conf.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        let v = v.trim();
        (k.trim() == clave && !v.is_empty() && v != "False").then(|| v.to_string())
    })
}

/// El mismo archivo, apuntando a la copia y sin procesos de más ni correo.
fn conf_de_copia(conf: &str) -> String {
    let nuevos = [
        ("db_name", BASE.to_string()),
        ("dbfilter", format!("^{BASE}$")),
        ("workers", "0".into()),
        ("max_cron_threads", "0".into()),
        ("smtp_server", "127.0.0.1".into()),
        ("smtp_port", "9".into()),
        ("logfile", "False".into()),
        ("http_port", "8069".into()),
    ];
    let mut salida = String::new();
    for linea in conf.lines() {
        let clave = linea.split_once('=').map(|(k, _)| k.trim());
        if clave.is_some_and(|k| nuevos.iter().any(|(n, _)| *n == k)) {
            continue;
        }
        salida.push_str(linea);
        salida.push('\n');
        if linea.trim() == "[options]" {
            for (k, v) in &nuevos {
                salida.push_str(&format!("{k} = {v}\n"));
            }
        }
    }
    salida
}

fn buscar_bd(web: &Value) -> Result<String, String> {
    let falta = "no sé cuál es el contenedor de PostgreSQL; dilo con --bd";
    let proyecto = web["Config"]["Labels"][PROYECTO].as_str().ok_or(falta)?;
    let filtro = format!("label={PROYECTO}={proyecto}");
    let todos = docker(&[
        "ps",
        "-a",
        "--filter",
        &filtro,
        "--format",
        "{{.Names}}\t{{.Image}}",
    ])?;
    let mut postgres = todos
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .filter(|(_, i)| i.contains("postgres") || i.contains("pgvector") || i.contains("postgis"));
    match (postgres.next(), postgres.next()) {
        (Some((nombre, _)), None) => Ok(nombre.into()),
        _ => Err(falta.into()),
    }
}

fn red(web: &Value) -> Result<String, String> {
    web["NetworkSettings"]["Networks"]
        .as_object()
        .and_then(|r| r.keys().next().cloned())
        .ok_or_else(|| "el contenedor de Odoo no tiene red".into())
}

fn entorno(web: &Value) -> Vec<(String, String)> {
    web["Config"]["Env"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str()?.split_once('='))
        // PATH es de la imagen; pasarlo cambiaría el del propio docker.
        .filter(|(n, _)| !matches!(*n, "PATH" | "HOME") && !n.starts_with("DOCKER_"))
        .map(|(n, v)| (n.to_string(), v.to_string()))
        .collect()
}

fn encender(estado: &Estado) -> Result<(), String> {
    docker(&["start", &estado.bd])?;
    let inicio = Instant::now();
    while inicio.elapsed() < Duration::from_secs(60) {
        if sql(estado, "postgres", "SELECT 1").is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Err(format!("{} no respondió en 60 s", estado.bd))
}

fn esperar_odoo(url: &str, limite: Duration) -> Result<(), String> {
    let inicio = Instant::now();
    while inicio.elapsed() < limite {
        if ureq::get(format!("http://{url}/web/login")).call().is_ok() {
            return Ok(());
        }
        let vivo = docker(&["inspect", "-f", "{{.State.Running}}", CONTENEDOR])?;
        if vivo != "true" {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    let registro = correr_todo(Command::new("docker").args(["logs", "--tail", "15", CONTENEDOR]))?;
    Err(format!("Odoo no arrancó en la copia:\n{registro}"))
}

fn sql(estado: &Estado, base: &str, orden: &str) -> Result<String, String> {
    docker(&[
        "exec",
        &estado.bd,
        "psql",
        "-U",
        &estado.usuario_bd,
        "-d",
        base,
        "-v",
        "ON_ERROR_STOP=1",
        "-qAtc",
        orden,
    ])
}

fn texto(v: &Value) -> Result<String, String> {
    v.as_str()
        .map(String::from)
        .ok_or_else(|| "docker no dio los datos del contenedor".into())
}

fn inspeccionar(nombre: &str) -> Result<Value, String> {
    let json = docker(&["container", "inspect", nombre])?;
    let lista: Value = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    Ok(lista[0].clone())
}

fn docker(args: &[&str]) -> Result<String, String> {
    correr(Command::new("docker").args(args))
}

fn correr(orden: &mut Command) -> Result<String, String> {
    let s = salida(orden)?;
    if !s.status.success() {
        return Err(String::from_utf8_lossy(&s.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&s.stdout).trim().to_string())
}

/// Odoo escribe su registro por stderr: aquí interesan los dos.
fn correr_todo(orden: &mut Command) -> Result<String, String> {
    let s = salida(orden)?;
    Ok([s.stdout, s.stderr]
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .concat())
}

fn salida(orden: &mut Command) -> Result<std::process::Output, String> {
    orden
        .stdin(Stdio::null())
        .output()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => "no encuentro docker".to_string(),
            _ => e.to_string(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn el_conf_de_la_copia_no_apunta_a_la_base_original() {
        let conf =
            "[options]\ndb_name = trabajo\ndb_password = x\ndbfilter = ^trabajo$\nworkers = 4\n";
        let nuevo = conf_de_copia(conf);
        assert!(!nuevo.contains("trabajo"));
        assert!(nuevo.contains("db_name = vitrina_copia\n"));
        assert!(nuevo.contains("db_password = x\n"));
        assert_eq!(nuevo.matches("workers").count(), 1);
    }

    #[test]
    fn montar_reemplaza_el_mismo_destino() {
        let web = json!({ "Mounts": [
            { "Type": "bind", "Source": "/a", "Destination": "/mnt/custom" },
            { "Type": "volume", "Name": "datos", "Source": "/v", "Destination": "/var/lib/odoo" },
        ]});
        let lista = montajes(&web, &["/tmp:/mnt/custom".into()]).unwrap();
        assert_eq!(lista.len(), 2);
        assert_eq!(lista[0].origen, "datos");
        assert_eq!(lista[1].destino, "/mnt/custom");
        assert_ne!(lista[1].origen, "/a");
    }

    #[test]
    fn los_valores_vacios_del_conf_no_cuentan() {
        assert_eq!(valor_conf("db_user = False", "db_user"), None);
        assert_eq!(
            valor_conf("db_user = odoo", "db_user").as_deref(),
            Some("odoo")
        );
    }
}
