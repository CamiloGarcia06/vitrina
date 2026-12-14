//! `vitrina claude`: abre Claude Code con imágenes dentro de herdr.
//!
//! herdr dibuja imágenes con el protocolo de kitty y lo confirma cuando se le
//! pregunta, pero se identifica como `libghostty`, un nombre que Claude Code no
//! reconoce, y por eso solo muestra el texto. Aquí Claude corre en una
//! pseudoterminal y lo único que se cambia es ese nombre, una vez; todo lo
//! demás pasa tal cual. Fuera de herdr no hay puente: se ejecuta Claude directo.

use nix::errno::Errno;
use nix::libc;
use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
use nix::pty::{ForkptyResult, Winsize, forkpty};
use nix::sys::signal::{SaFlags, SigAction, SigHandler, SigSet, Signal, kill, sigaction};
use nix::sys::termios::{SetArg, Termios, cfmakeraw, tcgetattr, tcsetattr};
use nix::sys::wait::{WaitStatus, waitpid};
use nix::unistd::{Pid, read, write};
use std::ffi::OsString;
use std::io::IsTerminal;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd};
use std::os::unix::process::CommandExt;
use std::process::{Command, ExitCode};
use std::sync::atomic::{AtomicBool, Ordering};

/// La respuesta a XTVERSION de herdr y la que Claude Code entiende.
const NOMBRE_HERDR: &[u8] = b"\x1bP>|libghostty";
const NOMBRE_CONOCIDO: &[u8] = b"\x1bP>|ghostty 1.2.0";
const FIN_RESPUESTA: &[u8] = b"\x1b\\";
/// Le dice al mod que aquí sí se dibujan imágenes.
const VARIABLE: &str = "VITRINA_PUENTE";

static CAMBIO_TAMANO: AtomicBool = AtomicBool::new(false);

extern "C" fn al_cambiar_tamano(_: libc::c_int) {
    CAMBIO_TAMANO.store(true, Ordering::Relaxed);
}

pub fn claude(argumentos: &[OsString]) -> Result<ExitCode, String> {
    let mut orden = Command::new("claude");
    orden.args(argumentos);
    let en_herdr = std::env::var("TERM_PROGRAM").is_ok_and(|v| v == "herdr");
    let interactivo = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    if !(en_herdr && interactivo) {
        return Err(no_arranca(&orden.exec()));
    }
    orden.env(VARIABLE, "1");
    presentarse_como_claude();
    con_puente(orden)
}

/// herdr reconoce a los agentes por el nombre del proceso que está en primer
/// plano, y ese es el puente: sin esto Claude no sale en su lista de agentes.
fn presentarse_como_claude() {
    #[cfg(target_os = "linux")]
    // SAFETY: PR_SET_NAME copia una cadena terminada en cero.
    unsafe {
        libc::prctl(libc::PR_SET_NAME, c"claude".as_ptr())
    };
}

fn no_arranca(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => "no encuentro `claude` en el PATH".into(),
        _ => format!("no pude abrir claude: {e}"),
    }
}

fn con_puente(mut orden: Command) -> Result<ExitCode, String> {
    let entrada = std::io::stdin();
    let salida = std::io::stdout();
    let original = tcgetattr(&entrada).map_err(|e| e.to_string())?;
    let tamano = leer_tamano(salida.as_fd());

    // SAFETY: este proceso tiene un solo hilo, y el hijo solo hace exec.
    let (hijo, maestro) =
        match unsafe { forkpty(Some(&tamano), Some(&original)) }.map_err(|e| e.to_string())? {
            ForkptyResult::Child => {
                let e = orden.exec();
                eprintln!("vitrina: {}", no_arranca(&e));
                std::process::exit(127);
            }
            ForkptyResult::Parent { child, master } => (child, master),
        };

    let accion = SigAction::new(
        SigHandler::Handler(al_cambiar_tamano),
        SaFlags::empty(),
        SigSet::empty(),
    );
    // SAFETY: el manejador solo escribe un atómico.
    unsafe { sigaction(Signal::SIGWINCH, &accion) }.map_err(|e| e.to_string())?;

    let _cruda = Cruda::poner(original)?;
    copiar(entrada.as_fd(), salida.as_fd(), maestro.as_fd(), hijo);
    // Si se cerró la terminal y Claude sigue vivo, se le avisa como haría ella.
    drop(maestro);
    Ok(esperar(hijo))
}

/// La terminal en modo crudo; al soltarla vuelve a como estaba.
struct Cruda(Termios);

impl Cruda {
    fn poner(original: Termios) -> Result<Self, String> {
        let mut cruda = original.clone();
        cfmakeraw(&mut cruda);
        tcsetattr(std::io::stdin(), SetArg::TCSANOW, &cruda).map_err(|e| e.to_string())?;
        Ok(Self(original))
    }
}

impl Drop for Cruda {
    fn drop(&mut self) {
        let _ = tcsetattr(std::io::stdin(), SetArg::TCSANOW, &self.0);
    }
}

fn leer_tamano(terminal: BorrowedFd<'_>) -> Winsize {
    let mut t = Winsize {
        ws_row: 24,
        ws_col: 80,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    // SAFETY: `t` es un winsize válido y vive durante toda la llamada.
    unsafe { libc::ioctl(terminal.as_raw_fd(), libc::TIOCGWINSZ, &mut t) };
    t
}

fn copiar(entrada: BorrowedFd<'_>, salida: BorrowedFd<'_>, maestro: BorrowedFd<'_>, hijo: Pid) {
    let mut bufer = vec![0u8; 64 * 1024];
    let mut nombre = Nombre::default();
    loop {
        if CAMBIO_TAMANO.swap(false, Ordering::Relaxed) {
            let t = leer_tamano(salida);
            // SAFETY: `t` es un winsize válido; el kernel avisa al hijo (SIGWINCH).
            unsafe { libc::ioctl(maestro.as_raw_fd(), libc::TIOCSWINSZ, &t) };
        }
        let mut quien = [
            PollFd::new(entrada, PollFlags::POLLIN),
            PollFd::new(maestro, PollFlags::POLLIN),
        ];
        match poll(&mut quien, PollTimeout::NONE) {
            Ok(_) => {}
            Err(Errno::EINTR) => continue,
            Err(_) => return,
        }
        let listo = |p: &PollFd<'_>| p.revents().is_some_and(|r| !r.is_empty());
        let (teclas, pintado) = (listo(&quien[0]), listo(&quien[1]));

        if pintado {
            match read(maestro, &mut bufer) {
                Ok(0) => return,
                Ok(n) if !escribir(salida, &bufer[..n]) => return,
                Ok(_) | Err(Errno::EINTR) => {}
                // EIO: Claude terminó y cerró su lado.
                Err(_) => return,
            }
        }
        if teclas {
            match read(entrada, &mut bufer) {
                Ok(n) if n > 0 => {
                    if !escribir(maestro, &nombre.corregir(&bufer[..n])) {
                        return;
                    }
                }
                Err(Errno::EINTR) => {}
                _ => {
                    let _ = kill(hijo, Signal::SIGHUP);
                    return;
                }
            }
        }
    }
}

fn escribir(destino: BorrowedFd<'_>, mut datos: &[u8]) -> bool {
    while !datos.is_empty() {
        match write(destino, datos) {
            Ok(n) => datos = &datos[n..],
            Err(Errno::EINTR) => {}
            Err(_) => return false,
        }
    }
    true
}

/// Cambia el nombre en la primera respuesta de herdr y después no toca nada,
/// para que un texto pegado que lo contenga llegue intacto.
#[derive(Default)]
struct Nombre {
    hecho: bool,
}

impl Nombre {
    fn corregir(&mut self, datos: &[u8]) -> Vec<u8> {
        if self.hecho {
            return datos.to_vec();
        }
        let Some(inicio) = buscar(datos, NOMBRE_HERDR) else {
            return datos.to_vec();
        };
        let resto = &datos[inicio + NOMBRE_HERDR.len()..];
        // El nombre puede traer la versión detrás: se quita hasta el cierre.
        let fin = buscar(resto, FIN_RESPUESTA).unwrap_or(0);
        self.hecho = true;
        [&datos[..inicio], NOMBRE_CONOCIDO, &resto[fin..]].concat()
    }
}

fn buscar(datos: &[u8], que: &[u8]) -> Option<usize> {
    datos.windows(que.len()).position(|v| v == que)
}

fn esperar(hijo: Pid) -> ExitCode {
    loop {
        match waitpid(hijo, None) {
            Ok(WaitStatus::Exited(_, codigo)) => {
                return ExitCode::from(u8::try_from(codigo).unwrap_or(1));
            }
            Ok(WaitStatus::Signaled(_, senal, _)) => {
                return ExitCode::from(128u8.wrapping_add(senal as u8));
            }
            Ok(_) | Err(Errno::EINTR) => {}
            Err(_) => return ExitCode::FAILURE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cambia_el_nombre_y_respeta_lo_que_hay_alrededor() {
        let mut n = Nombre::default();
        assert_eq!(
            n.corregir(b"ab\x1bP>|libghostty 0.9\x1b\\\x1b[?62c"),
            b"ab\x1bP>|ghostty 1.2.0\x1b\\\x1b[?62c"
        );
    }

    #[test]
    fn solo_corrige_la_primera_respuesta() {
        let mut n = Nombre::default();
        n.corregir(b"\x1bP>|libghostty\x1b\\");
        let pegado = b"\x1bP>|libghostty\x1b\\";
        assert_eq!(n.corregir(pegado), pegado);
    }

    #[test]
    fn lo_demas_pasa_igual() {
        let mut n = Nombre::default();
        assert_eq!(n.corregir("hola ñ".as_bytes()), "hola ñ".as_bytes());
    }
}
