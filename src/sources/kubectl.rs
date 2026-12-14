use std::time::Duration;

use tokio::process::Command;

use super::process;
use super::SourceError;

/// Adaptador de kubectl. Solo lectura: nunca `use-context`,
/// `set-context` ni `get-credentials`. M2 carga la lista de contextos;
/// los recursos del clúster se consultan a partir de M3.
pub struct Kubectl {
    pub bin: String,
    pub timeout: Duration,
}

impl Kubectl {
    pub fn new(bin: String, timeout: Duration) -> Result<Self, String> {
        if bin.is_empty() {
            return Err("el nombre del binario kubectl está vacío".to_string());
        }
        Ok(Self { bin, timeout })
    }

    async fn capture(
        &self,
        args: &[String],
        source: &'static str,
    ) -> Result<process::Output, SourceError> {
        // La lista de contextos es texto corto; el runner añade límites
        // y timeout iguales que para gcloud: un solo camino de ejecución.
        let mut cmd = Command::new(self.bin.clone());
        cmd.args(args.iter().cloned());
        process::run(&mut cmd, self.timeout)
            .await
            .map_err(|e| SourceError::from_process(source, e))
    }

    pub async fn current_context(&self) -> Result<String, SourceError> {
        let out = self
            .capture(
                &["config".to_string(), "current-context".to_string()],
                "kubectl context",
            )
            .await?;
        Ok(out.stdout.trim().to_string())
    }

    pub async fn contexts(&self) -> Result<Vec<String>, SourceError> {
        let out = self
            .capture(
                &[
                    "config".to_string(),
                    "get-contexts".to_string(),
                    "-o".to_string(),
                    "name".to_string(),
                ],
                "kubectl contexts",
            )
            .await?;
        Ok(out
            .stdout
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(String::from)
            .collect())
    }
}
