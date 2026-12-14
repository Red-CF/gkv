use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

/// Límite de stdout: una respuesta de clúster grande quepa aquí.
pub const MAX_STDOUT: usize = 32 * 1024 * 1024;
/// Límite de stderr: los errores de CLI son breves; un bucle ruidoso no
/// puede agotar la memoria.
pub const MAX_STDERR: usize = 256 * 1024;

#[derive(Debug)]
pub struct Output {
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug)]
pub enum ProcessError {
    /// El binario no está en PATH.
    MissingBinary {
        bin: String,
    },
    /// El hijo fue matado al expirar el plazo.
    Timeout,
    /// Un stream superó su límite y se abortó la lectura.
    OutputLimit {
        stream: &'static str,
    },
    /// Código de salida distinto de cero. Se conserva la salida parciales
    /// acotada porque gcloud puede emitir JSON antes de fallar.
    NonZero {
        code: Option<i32>,
        stdout: String,
        stderr: String,
    },
    Io(std::io::Error),
}

pub async fn run(command: &mut Command, timeout: Duration) -> Result<Output, ProcessError> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(ProcessError::MissingBinary {
                bin: command
                    .as_std()
                    .get_program()
                    .to_string_lossy()
                    .into_owned(),
            })
        }
        Err(e) => return Err(ProcessError::Io(e)),
    };

    // Ambos pipes se leen en paralelo: leer stdout completo antes de
    // stderr puede bloquear si el hijo llena el buffer de stderr primero.
    let mut stdout_pipe = child.stdout.take().expect("stdout piped");
    let mut stderr_pipe = child.stderr.take().expect("stderr piped");

    let awaited = tokio::time::timeout(timeout, async {
        let read_out = read_limited(&mut stdout_pipe, MAX_STDOUT, "stdout");
        let read_err = read_limited(&mut stderr_pipe, MAX_STDERR, "stderr");
        // Los errores de límite se propagan; el hijo muere abajo.
        tokio::join!(read_out, read_err)
    })
    .await;

    match awaited {
        Ok((Ok(stdout), stderr)) => {
            let stderr = stderr?;
            let status = child.wait().await.map_err(ProcessError::Io)?;
            if status.success() {
                Ok(Output { stdout, stderr })
            } else {
                Err(ProcessError::NonZero {
                    code: status.code(),
                    stdout,
                    stderr,
                })
            }
        }
        Ok((Err(limit_err), _)) => {
            let _ = child.kill().await;
            Err(limit_err)
        }
        Err(_elapsed) => {
            let _ = child.kill().await;
            Err(ProcessError::Timeout)
        }
    }
}

async fn read_limited<R: tokio::io::AsyncRead + Unpin>(
    reader: &mut R,
    cap: usize,
    stream: &'static str,
) -> Result<String, ProcessError> {
    let mut data = Vec::with_capacity(16 * 1024);
    let mut chunk = [0u8; 16 * 1024];
    loop {
        let read = reader.read(&mut chunk).await.map_err(ProcessError::Io)?;
        if read == 0 {
            break;
        }
        if data.len() + read > cap {
            return Err(ProcessError::OutputLimit { stream });
        }
        data.extend_from_slice(&chunk[..read]);
    }
    Ok(String::from_utf8_lossy(&data).into_owned())
}
