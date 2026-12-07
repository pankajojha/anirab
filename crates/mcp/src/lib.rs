//! World Train Atlas MCP server.
//!
//! Serves the Model Context Protocol over Streamable HTTP at `/mcp`
//! (Req 14.1). The server is stateless: no session store, every POST carries
//! its own JSON-RPC message and gets a JSON response, so it runs on a Lambda
//! Function URL behind CloudFront. The same [`router`] is served by
//! `lambda_http` in production and by axum on localhost in local mode.

pub mod a2ui_map;
pub mod catalog_data;
pub mod resources;
pub mod state;
pub mod tools;

use std::sync::Arc;

use axum::Router;
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};

use crate::state::TrainAtlas;
use crate::tools::AtlasServer;

/// The MCP endpoint path. CloudFront routes `/mcp*` here unchanged.
pub const MCP_PATH: &str = "/mcp";

/// Which `Host` headers the transport accepts (DNS-rebinding protection).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostPolicy {
    /// `localhost`, `127.0.0.1`, `::1` (local mode).
    Loopback,
    /// Exactly these hostnames or `host:port` authorities.
    Only(Vec<String>),
    /// Any host. Used on Lambda, where CloudFront sends the Function URL
    /// hostname (only known after deploy) and the Function URL itself is
    /// not reachable from a browser on a private network.
    Any,
}

impl HostPolicy {
    /// `MCP_ALLOWED_HOSTS` (comma-separated) when set, else `fallback`.
    pub fn from_env_or(fallback: HostPolicy) -> HostPolicy {
        match std::env::var("MCP_ALLOWED_HOSTS") {
            Ok(v) if !v.trim().is_empty() => HostPolicy::Only(
                v.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect(),
            ),
            _ => fallback,
        }
    }
}

/// Stateless, JSON-response Streamable HTTP configuration.
pub fn http_config(hosts: &HostPolicy) -> StreamableHttpServerConfig {
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_sse_keep_alive(None);
    match hosts {
        HostPolicy::Loopback => config,
        HostPolicy::Only(hosts) => config.with_allowed_hosts(hosts.clone()),
        HostPolicy::Any => config.disable_allowed_hosts(),
    }
}

/// The rmcp tower service; builds one [`AtlasServer`] per request.
pub fn mcp_service(
    state: Arc<TrainAtlas>,
    config: StreamableHttpServerConfig,
) -> StreamableHttpService<AtlasServer, NeverSessionManager> {
    StreamableHttpService::new(
        move || Ok(AtlasServer::new(state.clone())),
        Arc::new(NeverSessionManager::default()),
        config,
    )
}

/// HTTP router: `GET`/`POST` (and the other transport methods) at `/mcp`
/// and `/mcp/`; anything else is 404.
pub fn router(state: Arc<TrainAtlas>, hosts: &HostPolicy) -> Router {
    let service = mcp_service(state, http_config(hosts));
    Router::new()
        .route_service(MCP_PATH, service.clone())
        .route_service("/mcp/", service)
}
