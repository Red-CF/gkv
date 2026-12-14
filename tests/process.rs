use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

use gkv::sources::process::{self, ProcessError};
use tokio::process::Command;

fn fake_script(dir: &Path, name: &str, body: &str) -> String {
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/bash\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, Permissions::from_mode(0o755)).unwrap();
    path.to_string_lossy().into_owned()
}

fn bin(path: &str) -> Command {
    Command::new(path)
}

#[tokio::test]
async fn runner_produce_estados_distintos_para_cada_fallo() {
    let dir = tempfile::tempdir().unwrap();

    // 1. Binario ausente.
    let err = process::run(&mut bin("/no/existe/binary-xyz"), Duration::from_secs(1)).await;
    match err {
        Err(ProcessError::MissingBinary { bin }) => {
            assert!(bin.ends_with("binary-xyz"))
        }
        other => panic!("expected missing binary, got {other:?}"),
    }

    // 2. Timeout: el hijo es matado, el runner no espera 30 s.
    let sleeper = fake_script(dir.path(), "sleeper", "sleep 30");
    let started = std::time::Instant::now();
    let err = process::run(&mut bin(&sleeper), Duration::from_millis(300)).await;
    match err {
        Err(ProcessError::Timeout) => {}
        other => panic!("expected timeout, got {other:?}"),
    }
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "el runner no debe esperar al hijo dormido"
    );

    // 3. Exit distinto de cero con stderr.
    let failing = fake_script(
        dir.path(),
        "failing",
        "echo 'Required \"x\" permission(s)' >&2; exit 1",
    );
    let err = process::run(&mut bin(&failing), Duration::from_secs(5)).await;
    match err {
        Err(ProcessError::NonZero { code, stderr, .. }) => {
            assert_eq!(code, Some(1));
            assert!(stderr.contains("permission"));
        }
        other => panic!("expected non-zero, got {other:?}"),
    }

    // 4. JSON parcial seguido de exit != 0: se conserva como error y la
    // salida acotada queda disponible para diagnóstico.
    let partial = fake_script(
        dir.path(),
        "partial",
        "echo '[{\"a\":1}]'; echo boom >&2; exit 2",
    );
    let err = process::run(&mut bin(&partial), Duration::from_secs(5)).await;
    match err {
        Err(ProcessError::NonZero { stdout, stderr, .. }) => {
            assert!(stdout.contains(r#"[{"a":1}]"#));
            assert!(stderr.contains("boom"));
        }
        other => panic!("expected non-zero with partial stdout, got {other:?}"),
    }

    // 5. Límite de stderr: 300 KiB superan 256 KiB y la llamada falla sin
    // agotar memoria. El hijo es matado por kill_on_drop.
    let loud = fake_script(
        dir.path(),
        "loud",
        "head -c 307200 /dev/zero | tr '\\0' 'x' >&2; echo done",
    );
    let err = process::run(&mut bin(&loud), Duration::from_secs(10)).await;
    match err {
        Err(ProcessError::OutputLimit { stream }) => assert_eq!(stream, "stderr"),
        other => panic!("expected output limit, got {other:?}"),
    }
}

#[tokio::test]
async fn valores_del_usuario_viajan_como_un_argumento_limpio() {
    let dir = tempfile::tempdir().unwrap();
    let log_path = dir.path().join("argv.log");
    let recorder = fake_script(
        dir.path(),
        "recorder",
        "printf '%s\\n' \"$@\" >> \"$GKV_ARGV_LOG\"; echo '[]'",
    );

    // Valor con espacios, punto y coma y comillas: ningún shell debe
    // reinterpretarlo. Si el runner usara sh -c, el registro mostraría
    // los fragmentos como argv distinto.
    let dangerous = "p;id $(echo pwned) `echo pwned`".to_string();
    let mut cmd = bin(&recorder);
    cmd.env("GKV_ARGV_LOG", &log_path);
    cmd.arg("--project").arg(&dangerous);
    process::run(&mut cmd, Duration::from_secs(5))
        .await
        .expect("fake exits zero");

    let logged = std::fs::read_to_string(&log_path).unwrap();
    let lines: Vec<&str> = logged.lines().collect();
    assert_eq!(
        lines,
        vec!["--project", dangerous.as_str()],
        "cada valor viaja como un argumento único, sin interpolación"
    );
}

#[tokio::test]
async fn stdout_grande_dentro_del_limite_parsea_completo() {
    // Un inventario grande pero bajo el tope de 32 MiB debe cruzar
    // íntegro: el runner no trunca silenciosamente.
    let dir = tempfile::tempdir().unwrap();
    let big = fake_script(
        dir.path(),
        "big",
        "head -c 5242880 /dev/zero | tr '\\0' 'x'",
    );
    let out = process::run(&mut bin(&big), Duration::from_secs(15))
        .await
        .expect("5 MiB de stdout caben");
    assert_eq!(out.stdout.len(), 5_242_880);
}
