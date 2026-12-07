//! MCP server handler and tool router.
//!
//! Tools (`search_trains`, `get_country`, `get_train`, `list_deals`,
//! `list_in_development`) are added in task 11.2; the `ui://` renderer
//! resource in task 11.3. Each tool calls Core_Crate logic over
//! [`TrainAtlas`] and maps results with `a2ui_map` (Req 14.7).

use std::sync::Arc;

use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::model::{Implementation, ServerCapabilities, ServerConfig};
use rmcp::{tool_handler, tool_router, ServerHandler};

use crate::state::TrainAtlas;

pub const SERVER_NAME: &str = "train-atlas";

const INSTRUCTIONS: &str = "World Train Atlas: passenger trains by country with type, top speed, \
features, service classes, indicative prices, deals, and trains in development. Prices are \
indicative; the final fare is set on the operator website.";

/// One handler instance per request (stateless); the state is shared.
#[derive(Clone)]
pub struct AtlasServer {
    state: Arc<TrainAtlas>,
    tool_router: ToolRouter<Self>,
}

impl AtlasServer {
    pub fn new(state: Arc<TrainAtlas>) -> Self {
        Self { state, tool_router: Self::tool_router() }
    }

    pub fn state(&self) -> &TrainAtlas {
        &self.state
    }
}

// Empty until task 11.2 adds the `#[tool]` methods.
#[tool_router(allow_empty)]
impl AtlasServer {}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for AtlasServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().enable_resources().build())
            .with_server_info(
                Implementation::new(SERVER_NAME, env!("CARGO_PKG_VERSION")).with_title("World Train Atlas"),
            )
            .with_instructions(INSTRUCTIONS)
    }
}
