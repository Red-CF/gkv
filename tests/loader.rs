use std::time::Duration;

use gkv::loader::{Loader, Msg, Request};
use tokio::time::timeout;

/// La cadena worker → canal llega a la TUI: envía peticiones reales y
/// espera mensajes con plazos, sin importar si gcloud/kubectl existen
/// en esta máquina (entonces reciben error, que también es mensaje).
#[tokio::test]
async fn cada_peticion_recibe_una_respuesta() {
    let mut loader = Loader::start(Duration::from_secs(4));

    loader.tx.send(Request::Contexts { gen: 1 }).unwrap();
    let contexts = timeout(Duration::from_secs(10), async {
        loop {
            match loader.rx.recv().await {
                Some(msg @ Msg::Contexts { .. }) => break msg,
                Some(_) => continue,
                None => panic!("canal cerrado antes de respuesta"),
            }
        }
    })
    .await
    .expect("respuesta de Contexts en 10 s");
    match contexts {
        Msg::Contexts { gen: 1, result } => {
            // Con kubectl instalado la lista es o no vacía, pero siempre
            // hay respuesta (una lista vacía es distinta de un error).
            let _ = result;
        }
        other => panic!("respuesta equivocada: {other:?}"),
    }

    loader
        .tx
        .send(Request::Snapshot {
            gen: 2,
            context: "ctx-fantasma".to_string(),
            namespace: Some("default".to_string()),
        })
        .unwrap();
    let snapshot = timeout(Duration::from_secs(10), async {
        loop {
            match loader.rx.recv().await {
                Some(msg @ Msg::Snapshot { .. }) => break msg,
                Some(_) => continue,
                None => panic!("canal cerrado antes de respuesta"),
            }
        }
    })
    .await
    .expect("respuesta de Snapshot en 10 s");
    match snapshot {
        // El resultado puede ser error legítimo (contexto fantasma con
        // red o sin él); lo que debe existir es la respuesta misma.
        Msg::Snapshot { gen: 2, .. } => {}
        other => panic!("respuesta equivocada: {other:?}"),
    }
}
