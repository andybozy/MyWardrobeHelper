use std::future::Future;
use std::time::Duration;

use tokio::sync::watch;

use crate::error::{AppError, AppResult};
use crate::services::WardrobeService;

const DRAIN_LIMIT: Duration = Duration::from_secs(5);

pub(crate) type Shutdown = watch::Receiver<bool>;

pub(crate) async fn supervise<F, Fut>(service: &WardrobeService, serve: F) -> AppResult<()>
where
    F: FnOnce(Shutdown) -> Fut,
    Fut: Future<Output = AppResult<()>>,
{
    #[cfg(unix)]
    let signal = {
        use tokio::signal::unix::{SignalKind, signal};
        let mut interrupt = signal(SignalKind::interrupt())
            .map_err(|error| AppError::io("listen for SIGINT", error))?;
        let mut terminate = signal(SignalKind::terminate())
            .map_err(|error| AppError::io("listen for SIGTERM", error))?;
        async move {
            tokio::select! {
                _ = interrupt.recv() => Ok(()),
                _ = terminate.recv() => Ok(()),
            }
        }
    };
    #[cfg(not(unix))]
    let signal = tokio::signal::ctrl_c();

    let (closing, shutdown) = watch::channel(false);
    let serve = serve(shutdown);
    tokio::pin!(serve);
    tokio::select! {
        result = &mut serve => {
            service.cancel_analysis_for_shutdown();
            result
        }
        result = signal => {
            service.cancel_analysis_for_shutdown();
            closing.send_replace(true);
            let drain = tokio::time::timeout(DRAIN_LIMIT, serve).await;
            result.map_err(|error| AppError::io("wait for server shutdown signal", error))?;
            drain.unwrap_or(Ok(()))
        }
    }
}

pub(crate) async fn wait(mut shutdown: Shutdown) {
    let _ = shutdown.wait_for(|closing| *closing).await;
}
