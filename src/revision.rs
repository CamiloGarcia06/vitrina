//! `vitrina revision`: lo que cambió en la rama, para revisarlo en un panel.
//!
//! Junta el diff contra la rama base (con lo que aún no tiene commit) y, si el
//! repositorio usa nybo, la spec de la rama con sus requisitos y sus pruebas.
//! Solo lee: ni git ni los archivos cambian.

use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

/// El panel dibuja hasta 100 000 caracteres de una vez.
const DIFF_MAX: usize = 60_000;
/// El mod lee hasta 4 MiB de salida; al pasar a JSON el texto crece.
const TOTAL_MAX: usize = 1_500_000;
const CARPETA_NYBO: &str = ".nybo/";

#[derive(Serialize, Debug)]
pub struct Revision {
    pub repo: String,
    pub rama: Option<String>,
    pub base: String,
    pub spec: Option<Spec>,
    pub archivos: Vec<Archivo>,
}

#[derive(Serialize, Debug)]
pub struct Spec {
    pub titulo: String,
    pub estado: Option<String>,
    pub ciclo: Option<String>,
    pub requisitos: Vec<Requisito>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Requisito {
    pub id: String,
    pub titulo: String,
    pub pruebas: Vec<Prueba>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Prueba {
    pub id: String,
    pub hecha: bool,
    pub texto: String,
}

#[derive(Serialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Estado {
    Nuevo,
    Cambiado,
    Borrado,
    Renombrado,
}

#[derive(Serialize, Debug)]
pub struct Archivo {
    pub ruta: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub antes: Option<String>,
    pub estado: Estado,
    pub mas: usize,
    pub menos: usize,
    pub binario: bool,
    /// Los archivos del propio nybo (spec, evidencia, memoria) van aparte.
    pub nybo: bool,
    /// Nuevo y sin `git add`: puede no ser parte del trabajo.
    pub suelto: bool,
    pub diff: String,
    /// El diff no cabía entero.
    pub cortado: bool,
}

pub fn revisar(carpeta: &Path) -> Result<Revision, String> {
    let raiz = PathBuf::from(
        git(carpeta, &["rev-parse", "--show-toplevel"])
            .map_err(|_| format!("{} no está en un repositorio de git", carpeta.display()))?
            .trim_end(),
    );
    let rama = git(&raiz, &["symbolic-ref", "--quiet", "--short", "HEAD"])
        .ok()
        .map(|r| r.trim().to_string());
    let plan = rama.as_deref().and_then(|r| plan_de(&raiz, r));
    let (base, desde) = base_de(&raiz, plan.as_ref().and_then(|p| p.dato("base_branch")))?;

    let mut archivos = cambios(&raiz, &desde)?;
    archivos.extend(sin_seguir(&raiz)?);
    archivos.sort_by(|a, b| (a.nybo, &a.ruta).cmp(&(b.nybo, &b.ruta)));
    limitar(&mut archivos);

    Ok(Revision {
        repo: raiz
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        rama,
        base,
        spec: plan.map(|p| p.spec()),
        archivos,
    })
}

// --- git ---

fn git_crudo(carpeta: &Path, argumentos: &[&str]) -> Result<std::process::Output, String> {
    Command::new("git")
        .arg("-C")
        .arg(carpeta)
        // Rutas con tildes tal cual, y sin tocar el índice al consultar.
        .args(["-c", "core.quotePath=false", "--no-optional-locks"])
        .args(argumentos)
        .output()
        .map_err(|e| format!("no pude ejecutar git: {e}"))
}

fn git(carpeta: &Path, argumentos: &[&str]) -> Result<String, String> {
    let salida = git_crudo(carpeta, argumentos)?;
    if !salida.status.success() {
        return Err(format!(
            "git {}: {}",
            argumentos[0],
            String::from_utf8_lossy(&salida.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&salida.stdout).into_owned())
}

/// La rama base y el commit del que salió esta: primero la que dice la spec y,
/// si no, la principal del repositorio.
fn base_de(raiz: &Path, pedida: Option<&str>) -> Result<(String, String), String> {
    let principal = git(
        raiz,
        &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
    )
    .ok()
    .map(|r| r.trim().trim_start_matches("origin/").to_string());
    let nombres = pedida
        .map(str::to_string)
        .into_iter()
        .chain(principal)
        .chain(["main".into(), "master".into()]);
    for nombre in nombres {
        for referencia in [
            format!("refs/remotes/origin/{nombre}"),
            format!("refs/heads/{nombre}"),
        ] {
            if let Ok(commit) = git(raiz, &["merge-base", &referencia, "HEAD"]) {
                return Ok((nombre, commit.trim().to_string()));
            }
        }
    }
    Err("no encontré la rama base (ni la de la spec, ni main, ni master)".into())
}

const OPCIONES_DIFF: [&str; 6] = [
    "--no-color",
    "--no-ext-diff",
    "--no-textconv",
    "--find-renames",
    // Un submódulo con cosas a medias no es un cambio de esta rama.
    "--ignore-submodules=dirty",
    "--src-prefix=a/",
];

fn diff(raiz: &Path, extra: &[&str]) -> Result<String, String> {
    let mut argumentos = vec!["diff"];
    argumentos.extend(OPCIONES_DIFF);
    argumentos.push("--dst-prefix=b/");
    argumentos.extend(extra);
    git(raiz, &argumentos)
}

/// Los archivos con seguimiento que cambiaron desde `desde`, con commit o sin él.
fn cambios(raiz: &Path, desde: &str) -> Result<Vec<Archivo>, String> {
    let lista = diff(raiz, &["--name-status", "-z", desde, "--"])?;
    let mut campos = lista.split('\0').filter(|c| !c.is_empty());
    let mut archivos = Vec::new();
    while let Some(letra) = campos.next() {
        let falta = || "git diff: lista de archivos incompleta".to_string();
        let primera = campos.next().ok_or_else(falta)?.to_string();
        let (antes, ruta, estado) = match letra.as_bytes()[0] {
            b'R' | b'C' => (
                Some(primera),
                campos.next().ok_or_else(falta)?.to_string(),
                Estado::Renombrado,
            ),
            b'A' => (None, primera, Estado::Nuevo),
            b'D' => (None, primera, Estado::Borrado),
            _ => (None, primera, Estado::Cambiado),
        };
        archivos.push(Archivo::nuevo(ruta, antes, estado));
    }

    let parche = diff(raiz, &["--patch", desde, "--"])?;
    let secciones = separar(&parche);
    if secciones.len() == archivos.len() {
        for (archivo, seccion) in archivos.iter_mut().zip(secciones) {
            archivo.leer(seccion);
        }
    } else {
        // Un cambio de tipo (archivo ↔ enlace) ocupa dos secciones: uno por uno.
        for archivo in &mut archivos {
            let mut rutas = vec!["--patch", desde, "--"];
            rutas.extend(archivo.antes.as_deref());
            rutas.push(&archivo.ruta);
            let seccion = diff(raiz, &rutas)?;
            archivo.leer(&seccion);
        }
    }
    Ok(archivos)
}

/// Los archivos nuevos que git todavía no sigue.
fn sin_seguir(raiz: &Path) -> Result<Vec<Archivo>, String> {
    let lista = git(raiz, &["ls-files", "--others", "--exclude-standard", "-z"])?;
    lista
        .split('\0')
        // Un repositorio dentro de otro sale como carpeta, sin nada que comparar.
        .filter(|r| !r.is_empty() && !r.ends_with('/'))
        .map(|ruta| {
            let mut archivo = Archivo::nuevo(ruta.to_string(), None, Estado::Nuevo);
            archivo.suelto = true;
            let mut argumentos = vec!["diff", "--no-index"];
            argumentos.extend(OPCIONES_DIFF);
            argumentos.extend(["--dst-prefix=b/", "--", "/dev/null", ruta]);
            // Con --no-index, el código 1 solo dice que hay diferencias.
            let salida = git_crudo(raiz, &argumentos)?;
            archivo.leer(&String::from_utf8_lossy(&salida.stdout));
            Ok(archivo)
        })
        .collect()
}

/// Una sección por archivo. Las líneas de contenido empiezan por espacio, + o -,
/// así que «diff --git» al principio de una línea siempre es una cabecera.
fn separar(parche: &str) -> Vec<&str> {
    let mut inicios: Vec<usize> = Vec::new();
    let mut posicion = 0;
    for linea in parche.split_inclusive('\n') {
        if linea.starts_with("diff --git ") {
            inicios.push(posicion);
        }
        posicion += linea.len();
    }
    let fines = inicios.iter().skip(1).copied().chain([parche.len()]);
    inicios
        .iter()
        .copied()
        .zip(fines)
        .map(|(a, b)| &parche[a..b])
        .collect()
}

impl Archivo {
    fn nuevo(ruta: String, antes: Option<String>, estado: Estado) -> Self {
        Archivo {
            nybo: ruta.starts_with(CARPETA_NYBO),
            ruta,
            antes,
            estado,
            mas: 0,
            menos: 0,
            binario: false,
            suelto: false,
            diff: String::new(),
            cortado: false,
        }
    }

    /// Toma de la sección de git lo que se dibuja: solo los bloques `@@`.
    fn leer(&mut self, seccion: &str) {
        let Some(inicio) = seccion
            .starts_with("@@ ")
            .then_some(0)
            .or_else(|| seccion.find("\n@@ ").map(|i| i + 1))
        else {
            self.binario = seccion.lines().any(|l| l.starts_with("Binary files "));
            return;
        };
        let bloques = &seccion[inicio..];
        for linea in bloques.split('\n') {
            match linea.as_bytes().first() {
                Some(b'+') => self.mas += 1,
                Some(b'-') => self.menos += 1,
                _ => {}
            }
        }
        (self.diff, self.cortado) = recortar(&limpiar(bloques), DIFF_MAX);
    }
}

/// El panel rechaza los caracteres de control, salvo tabulador y salto de línea.
fn limpiar(texto: &str) -> String {
    texto
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect()
}

/// Corta por líneas y rehace la cabecera del último bloque: un bloque con menos
/// líneas de las que anuncia no se dibuja como diff.
fn recortar(diff: &str, max: usize) -> (String, bool) {
    if diff.len() <= max {
        return (diff.to_string(), false);
    }
    let mut salida = String::new();
    let mut cabecera = 0;
    for linea in diff.split_inclusive('\n') {
        if salida.len() + linea.len() > max {
            break;
        }
        if linea.starts_with("@@ ") {
            cabecera = salida.len();
        }
        salida.push_str(linea);
    }
    let ultimo = salida.split_off(cabecera);
    let mut lineas = ultimo.splitn(2, '\n');
    let (titulo, cuerpo) = (lineas.next().unwrap_or(""), lineas.next().unwrap_or(""));
    let (mut viejas, mut nuevas) = (0, 0);
    for linea in cuerpo.lines() {
        match linea.as_bytes().first() {
            Some(b'-') => viejas += 1,
            Some(b'+') => nuevas += 1,
            Some(b'\\') => {}
            _ => {
                viejas += 1;
                nuevas += 1;
            }
        }
    }
    if viejas + nuevas > 0 {
        let mut partes = titulo.split(' ').skip(1);
        let inicio = |p: Option<&str>| {
            p.and_then(|p| p[1..].split(',').next().map(str::to_string))
                .unwrap_or_else(|| "1".into())
        };
        let (a, b) = (inicio(partes.next()), inicio(partes.next()));
        salida.push_str(&format!("@@ -{a},{viejas} +{b},{nuevas} @@\n{cuerpo}"));
    }
    (salida, true)
}

/// Entre todos no pueden pasar de lo que el mod alcanza a leer.
fn limitar(archivos: &mut [Archivo]) {
    let mut total = 0;
    for archivo in archivos {
        if total + archivo.diff.len() > TOTAL_MAX {
            archivo.diff.clear();
            archivo.cortado = true;
        }
        total += archivo.diff.len();
    }
}

// --- nybo ---

struct Plan {
    carpeta: PathBuf,
    datos: HashMap<String, String>,
}

/// El plan cuya rama es la actual; si hay varios, el que cambió de último.
fn plan_de(raiz: &Path, rama: &str) -> Option<Plan> {
    let mut encontrados: Vec<(SystemTime, Plan)> = Vec::new();
    let mut pendientes = vec![raiz.join(CARPETA_NYBO).join("plans")];
    while let Some(carpeta) = pendientes.pop() {
        for entrada in fs::read_dir(&carpeta).into_iter().flatten().flatten() {
            let ruta = entrada.path();
            if entrada.file_type().is_ok_and(|t| t.is_dir()) {
                pendientes.push(ruta);
            } else if entrada.file_name() == "status.yaml" {
                let datos = datos_sueltos(&fs::read_to_string(&ruta).unwrap_or_default());
                if datos.get("branch").is_some_and(|b| b == rama) {
                    let cambio = entrada.metadata().and_then(|m| m.modified());
                    encontrados.push((
                        cambio.unwrap_or(SystemTime::UNIX_EPOCH),
                        Plan {
                            carpeta: carpeta.clone(),
                            datos,
                        },
                    ));
                }
            }
        }
    }
    encontrados
        .into_iter()
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, plan)| plan)
}

/// Los `clave: valor` del primer nivel. Es todo lo que se necesita de
/// status.yaml; las listas y los textos largos se saltan.
fn datos_sueltos(yaml: &str) -> HashMap<String, String> {
    yaml.lines()
        .filter(|l| l.starts_with(|c: char| c.is_ascii_alphabetic()))
        .filter_map(|l| l.split_once(':'))
        .map(|(clave, valor)| {
            let valor = valor.split(" #").next().unwrap_or("").trim();
            (
                clave.to_string(),
                valor.trim_matches(['"', '\'']).to_string(),
            )
        })
        .filter(|(_, v)| !v.is_empty() && v != "null" && v != "~")
        .collect()
}

impl Plan {
    fn dato(&self, clave: &str) -> Option<&str> {
        self.datos.get(clave).map(String::as_str)
    }

    fn spec(&self) -> Spec {
        let leer = |nombre: &str| fs::read_to_string(self.carpeta.join(nombre)).unwrap_or_default();
        let spec = leer("spec.md");
        let titulo = spec
            .lines()
            .find_map(|l| l.strip_prefix("# "))
            .map(|t| {
                t.trim()
                    .trim_end_matches("- Technical Specification")
                    .trim()
                    .to_string()
            })
            .or_else(|| self.dato("feature").map(str::to_string))
            .unwrap_or_default();
        Spec {
            titulo: limpiar(&titulo),
            estado: self.dato("status").map(str::to_string),
            ciclo: self.dato("latest_cycle").map(str::to_string),
            requisitos: requisitos(&spec, &pruebas(&leer("progress.md"))),
        }
    }
}

/// Las filas `- [x] `[TC-001]` _[UNIT]_ — texto` de progress.md, en orden.
fn pruebas(progreso: &str) -> Vec<Prueba> {
    progreso
        .lines()
        .filter_map(|linea| {
            let linea = linea.trim_start();
            let hecha = linea.starts_with("- [x]") || linea.starts_with("- [X]");
            if !hecha && !linea.starts_with("- [ ]") {
                return None;
            }
            let (_, resto) = linea.split_once("[TC-")?;
            let (numero, resto) = resto.split_once(']')?;
            let texto = resto.split_once('—').map_or("", |(_, t)| t).trim();
            Some(Prueba {
                id: format!("TC-{numero}"),
                hecha,
                texto: limpiar(texto),
            })
        })
        .collect()
}

/// Los `### REQ-001: título` de la spec con las pruebas de su tabla. Una prueba
/// que progress.md no nombra cuenta como pendiente.
fn requisitos(spec: &str, hechas: &[Prueba]) -> Vec<Requisito> {
    let mut lista: Vec<Requisito> = Vec::new();
    let mut dentro = false;
    for linea in spec.lines() {
        if let Some(titulo) = linea.strip_prefix("### REQ-") {
            let (numero, titulo) = titulo.split_once(':').unwrap_or((titulo, ""));
            lista.push(Requisito {
                id: format!("REQ-{}", numero.trim()),
                titulo: limpiar(titulo.trim()),
                pruebas: Vec::new(),
            });
            dentro = true;
        } else if linea.starts_with("## ") || linea.starts_with("### ") {
            dentro = false;
        } else if dentro && linea.trim_start().starts_with('|') {
            let mut celdas = linea.trim().trim_matches('|').split('|').map(str::trim);
            let id = celdas.next().unwrap_or("").trim_matches('`');
            if !id.starts_with("TC-") {
                continue;
            }
            let conocida = hechas.iter().find(|p| p.id == id);
            let texto = conocida.map(|p| p.texto.clone()).filter(|t| !t.is_empty());
            lista
                .last_mut()
                .expect("dentro de uno")
                .pruebas
                .push(Prueba {
                    id: id.to_string(),
                    hecha: conocida.is_some_and(|p| p.hecha),
                    texto: texto
                        .unwrap_or_else(|| limpiar(&celdas.next().unwrap_or("").replace("**", ""))),
                });
        }
    }
    lista
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Repo(tempfile::TempDir);

    impl Repo {
        /// Un repositorio con un commit en `main` y la rama `feature/saludo`.
        fn nuevo() -> Self {
            let repo = Repo(tempfile::tempdir().unwrap());
            repo.git(&["init", "-q", "-b", "main"]);
            repo.git(&["config", "user.name", "Prueba"]);
            repo.git(&["config", "user.email", "prueba@example.com"]);
            repo.git(&["config", "commit.gpgsign", "false"]);
            repo.escribir("saludo.py", "def saludo():\n    return 'hola'\n");
            repo.escribir("viejo.txt", "uno\ndos\ntres\ncuatro\ncinco\n");
            repo.escribir("sobra.txt", "adiós\n");
            repo.guardar("inicio");
            repo.git(&["switch", "-q", "-c", "feature/saludo"]);
            repo
        }

        fn git(&self, argumentos: &[&str]) {
            git(self.0.path(), argumentos).unwrap();
        }

        fn escribir(&self, ruta: &str, texto: impl AsRef<[u8]>) {
            let ruta = self.0.path().join(ruta);
            fs::create_dir_all(ruta.parent().unwrap()).unwrap();
            fs::write(ruta, texto).unwrap();
        }

        fn guardar(&self, mensaje: &str) {
            self.git(&["add", "-A"]);
            self.git(&["commit", "-q", "-m", mensaje]);
        }

        fn revisar(&self) -> Revision {
            revisar(self.0.path()).unwrap()
        }
    }

    fn archivo<'a>(r: &'a Revision, ruta: &str) -> &'a Archivo {
        r.archivos
            .iter()
            .find(|a| a.ruta == ruta)
            .unwrap_or_else(|| panic!("falta {ruta} en {:?}", r.archivos))
    }

    const SPEC: &str = "# Saludo formal - Technical Specification\n\n## Requirements\n\n\
        ### REQ-001: Saluda de usted\n\n| ID | Given/When/Then | Type |\n|---|---|---|\n\
        | TC-001 | **Given** una persona **When** entra **Then** saluda | UNIT |\n\
        | TC-002 | **Given** nadie **Then** calla | UNIT |\n\n## Solution\n\n\
        | T1 | TC-001 | nada |\n";
    const PROGRESO: &str = "#### Test Cases\n\n- [x] `[TC-001]` _[UNIT]_ — saluda al entrar\n- [ ] `[TC-002]` _[UNIT]_\n";

    #[test]
    fn junta_commits_y_cambios_sin_guardar() {
        let repo = Repo::nuevo();
        repo.escribir("saludo.py", "def saludo():\n    return 'buenas'\n");
        repo.guardar("con commit");
        repo.escribir("viejo.txt", "uno\ndos\ntres\ncuatro\nseis\n");
        repo.escribir("año nuevo.txt", "sin seguir\n");

        let r = repo.revisar();
        assert_eq!(r.rama.as_deref(), Some("feature/saludo"));
        assert_eq!(r.base, "main");
        assert!(r.spec.is_none());
        assert_eq!(r.archivos.len(), 3);
        let saludo = archivo(&r, "saludo.py");
        assert_eq!((saludo.mas, saludo.menos), (1, 1));
        assert!(saludo.diff.starts_with("@@ -1,2 +1,2 @@"));
        assert!(saludo.diff.contains("+    return 'buenas'"));
        assert_eq!(archivo(&r, "viejo.txt").estado, Estado::Cambiado);
        let nuevo = archivo(&r, "año nuevo.txt");
        assert_eq!((nuevo.estado, nuevo.mas), (Estado::Nuevo, 1));
        assert!(nuevo.diff.contains("+sin seguir"));
        assert!(nuevo.suelto && !saludo.suelto);
    }

    #[test]
    fn distingue_borrado_renombrado_y_binario() {
        let repo = Repo::nuevo();
        repo.git(&["rm", "-q", "sobra.txt"]);
        repo.git(&["mv", "viejo.txt", "otro.txt"]);
        repo.escribir("logo.png", [0u8, 159, 146, 150, 0]);
        repo.guardar("cambios");
        repo.escribir("suelto.bin", [0u8, 1, 2]);

        let r = repo.revisar();
        assert_eq!(archivo(&r, "sobra.txt").estado, Estado::Borrado);
        assert_eq!(archivo(&r, "sobra.txt").menos, 1);
        let otro = archivo(&r, "otro.txt");
        assert_eq!(otro.estado, Estado::Renombrado);
        assert_eq!(otro.antes.as_deref(), Some("viejo.txt"));
        assert!(otro.diff.is_empty() && !otro.binario);
        assert!(archivo(&r, "logo.png").binario);
        assert!(archivo(&r, "suelto.bin").binario);
    }

    #[test]
    fn un_cambio_de_tipo_no_corre_los_diffs() {
        let repo = Repo::nuevo();
        fs::remove_file(repo.0.path().join("saludo.py")).unwrap();
        std::os::unix::fs::symlink("viejo.txt", repo.0.path().join("saludo.py")).unwrap();
        repo.escribir("viejo.txt", "uno\ndos\ntres\ncuatro\nseis\n");

        assert!(archivo(&repo.revisar(), "viejo.txt").diff.contains("+seis"));
    }

    #[test]
    fn lee_la_spec_de_la_rama_y_pone_nybo_al_final() {
        let repo = Repo::nuevo();
        repo.git(&["branch", "release", "main"]);
        let plan = ".nybo/plans/saludo";
        let estado = "feature: saludo\nstatus: verified\nbase_branch: release\n\
            branch: \"feature/saludo\"\nlatest_cycle: 2\ncycles:\n  - branch: otra\n";
        repo.escribir(&format!("{plan}/status.yaml"), estado);
        repo.escribir(&format!("{plan}/spec.md"), SPEC);
        repo.escribir(&format!("{plan}/progress.md"), PROGRESO);
        repo.escribir(".nybo/plans/otro/status.yaml", "branch: feature/otra\n");
        repo.escribir("zeta.txt", "z\n");

        let r = repo.revisar();
        assert_eq!(r.base, "release");
        assert_eq!(r.archivos[0].ruta, "zeta.txt");
        assert!(r.archivos[1..].iter().all(|a| a.nybo));
        let spec = r.spec.unwrap();
        assert_eq!(spec.titulo, "Saludo formal");
        assert_eq!(spec.estado.as_deref(), Some("verified"));
        assert_eq!(spec.ciclo.as_deref(), Some("2"));
        let prueba = |id: &str, hecha, texto: &str| Prueba {
            id: id.into(),
            hecha,
            texto: texto.into(),
        };
        assert_eq!(
            spec.requisitos,
            [Requisito {
                id: "REQ-001".into(),
                titulo: "Saluda de usted".into(),
                pruebas: vec![
                    prueba("TC-001", true, "saluda al entrar"),
                    prueba("TC-002", false, "Given nadie Then calla"),
                ],
            }]
        );
    }

    #[test]
    fn un_diff_largo_se_corta_con_la_cabecera_al_dia() {
        let diff = format!("@@ -0,0 +1,100 @@\n{}", "+linea\n".repeat(100));
        let (corto, cortado) = recortar(&diff, 60);
        assert!(cortado);
        assert_eq!(corto, format!("@@ -0,0 +1,6 @@\n{}", "+linea\n".repeat(6)));
        assert!(!recortar("@@ -1 +1 @@\n-a\n+b\n", 60).1);
    }

    #[test]
    fn quita_los_caracteres_de_control() {
        let repo = Repo::nuevo();
        repo.escribir("color.txt", "\x1b[31mrojo\r\n\tfin\n");
        let diff = &repo.revisar().archivos[0].diff;
        assert!(diff.contains("+[31mrojo\n+\tfin\n"), "{diff:?}");
    }

    #[test]
    fn sin_cambios_y_sin_repositorio() {
        assert!(Repo::nuevo().revisar().archivos.is_empty());
        let suelta = tempfile::tempdir().unwrap();
        assert!(revisar(suelta.path()).unwrap_err().contains("repositorio"));
    }
}
