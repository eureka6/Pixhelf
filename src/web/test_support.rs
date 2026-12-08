//! Set up the same HTTP stack in embedded and external frontend tests.
use super::{AppState, Router};
use crate::auth::AuthConfig;

pub(crate) fn router(state: AppState, config: AuthConfig) -> Router {
    #[cfg(feature = "external-frontend")]
    super::frontend::external::tests::initialize();

    super::router(state, config)
}

pub(super) fn asset_version() -> String {
    #[cfg(not(feature = "external-frontend"))]
    {
        super::frontend::ASSET_VERSION.to_owned()
    }
    #[cfg(feature = "external-frontend")]
    {
        super::frontend::external::tests::initialize()
    }
}
