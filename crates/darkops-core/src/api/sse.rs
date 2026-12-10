use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::State;
use axum::response::sse::{Event, KeepAlive, Sse};
use futures::stream::{Stream, StreamExt};
use tokio_stream::wrappers::errors::BroadcastStreamRecvError;
use tokio_stream::wrappers::BroadcastStream;

use crate::engine::PipelineRunner;

/// Server-Sent Events stream broadcasting live `PipelineEvent` updates to the dashboard.
pub async fn events_handler(
    State(runner): State<Arc<PipelineRunner>>,
) -> Sse<impl Stream<Item = std::result::Result<Event, Infallible>>> {
    let rx = runner.subscribe_events();

    let stream = BroadcastStream::new(rx).filter_map(|item| async move {
        match item {
            Ok(event) => match serde_json::to_string(&event) {
                Ok(payload) => Some(Ok(Event::default().event("pipeline_event").data(payload))),
                Err(err) => {
                    tracing::warn!(error = %err, "Falha ao serializar PipelineEvent para SSE");
                    None
                }
            },
            Err(BroadcastStreamRecvError::Lagged(skipped)) => {
                tracing::warn!(skipped, "Stream SSE perdeu eventos por lag; continuando");
                None
            }
        }
    });

    Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("ping"),
    )
}
