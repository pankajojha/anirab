//! `/docs`: how to connect an AI assistant to the read-only MCP server.
//!
//! Static HTML. `/assets/docs.js` adds working "Copy" buttons (hidden without
//! JS via `js-only`); without it the URL and every command are selectable text.
//! Vendor menu names change often, so the steps say "look for" and link to the
//! vendor's own help.
use dioxus::prelude::*;

use crate::links::ExternalLink;

pub const SERVER_URL: &str = "https://anirab.com/mcp";
pub const DISCOVERY_URL: &str = "https://anirab.com/.well-known/mcp.json";
pub const RENDERER_URI: &str = "ui://train-atlas/renderer";
pub const RENDERER_MIME: &str = "text/html;profile=mcp-app";

pub const CHECK_CURL: &str = "curl -s https://anirab.com/mcp \\\n  -H 'Content-Type: application/json' \\\n  -H 'Accept: application/json, text/event-stream' \\\n  -d '{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}'";
const CLAUDE_CODE: &str = "claude mcp add --transport http ilovetrain https://anirab.com/mcp";
const GEMINI: &str = "gemini mcp add --transport http ilovetrain https://anirab.com/mcp";
const CODEX: &str = "codex mcp add ilovetrain --url https://anirab.com/mcp\ncodex mcp list";
const MCP_JSON: &str = "{\n  \"mcpServers\": {\n    \"ilovetrain\": {\n      \"url\": \"https://anirab.com/mcp\"\n    }\n  }\n}";
const RESPONSES: &str = "{\n  \"model\": \"YOUR_MODEL\",\n  \"tools\": [\n    {\n      \"type\": \"mcp\",\n      \"server_label\": \"ilovetrain\",\n      \"server_url\": \"https://anirab.com/mcp\",\n      \"require_approval\": \"never\"\n    }\n  ],\n  \"input\": \"Which trains in Japan go faster than 300 km/h?\"\n}";
const API_EXAMPLES: &str = "GET /api/v1/countries/in/search?q=rajdhani\nGET /api/v1/countries/in/types\nGET /api/v1/countries/in/types/{code}\nGET /api/v1/countries/in/trains/{number}\nGET /api/v1/countries/in/stations/{code}\nGET /api/v1/countries/in/between?from=NDLS&to=BCT";

/// (name, what it does). Descriptions follow `crates/edge/src/mcp.rs`.
pub const TOOLS: [(&str, &str, &str); 5] = [
    (
        "search_trains",
        "Search operating trains and trains in development by free text (name, operator, country, station), country codes, train type, minimum top speed and availability. Returns train cards with indicative lowest prices and deal badges.",
        "q, country[], type[], min_speed_kmh, availability[], sort, dir",
    ),
    (
        "get_country",
        "All operating trains and trains in development for one country, by ISO 3166-1 alpha-2 code (for example JP, FR, IN).",
        "code (required)",
    ),
    (
        "get_train",
        "Full details of one train by slug: operator, type, top speed, features, service classes, routes with stations, current indicative prices and availability, and the official booking link.",
        "slug (required)",
    ),
    (
        "list_deals",
        "Current fare deals (fresh prices well below the 30-day median, or operator promotions), highest savings first.",
        "none",
    ),
    (
        "list_in_development",
        "Trains and rail lines in development (announced, under construction, testing, delayed) with construction start and planned completion dates, earliest completion first.",
        "none",
    ),
];

const FEATURES: [(&str, &str); 6] = [
    ("World trains by country", "Operating trains and trains in development for every country in the atlas: speeds, operators, routes, service classes."),
    ("India timetable", "5,208 Indian trains with stops, stations and trains between stations. The data is a 2016 snapshot."),
    ("Deals and indicative prices", "Lowest indicative fares, availability and deal badges. The final fare is always set on the operator's website."),
    ("Cards in ChatGPT", "In ChatGPT, results appear as cards through an MCP App with an A2UI renderer. Other clients get plain text and JSON."),
    ("Cloudflare Workers edge", "The server runs on Cloudflare Workers, close to you, and answers with stateless JSON."),
    ("Read-only, no key", "Every tool only reads data. No sign-in, no API key, no account."),
];

const PROMPTS: [&str; 6] = [
    "Which trains in Japan run faster than 300 km/h, and what do they cost?",
    "Compare the Rajdhani Express and the Shatabdi Express.",
    "Show me the cheapest current train deals in Europe.",
    "What high-speed lines are under construction, and when do they open?",
    "Find trains from New Delhi (NDLS) to Mumbai Central (BCT) in the India timetable.",
    "Tell me about luxury trains in India.",
];

/// Code in a labelled, keyboard-focusable region that wraps long lines, so it can be read
/// and selected on a phone. `id` lets `docs.js` find the text to copy.
#[component]
fn CodeBlock(label: String, id: String, code: String, #[props(default = false)] copy: bool) -> Element {
    rsx! {
        div { class: "code-wrap",
            div { class: "code-region", role: "region", tabindex: "0", "aria-label": "{label}",
                pre { class: "code-block", code { id: "{id}", "{code}" } }
            }
            if copy {
                button { r#type: "button", class: "btn-secondary js-only", "data-copy": "{id}", "aria-label": "Copy: {label}", "Copy" }
            }
        }
    }
}

#[component]
fn ClientCard(id: String, title: String, children: Element) -> Element {
    rsx! {
        li { id: "{id}", class: "client-card", "data-client": "{id}",
            h3 { class: "text-lg font-semibold", "{title}" }
            {children}
        }
    }
}

const H2: &str = "mb-3 text-xl font-semibold";
const SECTION: &str = "mt-10";

#[component]
pub fn DocsPage() -> Element {
    rsx! {
        header { class: "docs-hero",
            h1 { class: "text-2xl font-bold md:text-4xl", "Connect i love train to your AI assistant" }
            p { class: "mt-3 max-w-prose text-lg",
                "Ask your assistant about trains in plain words. It reads the same data as this site through the Model Context Protocol (MCP). "
                "The server is read-only and needs no sign-in or API key."
            }
        }

        section { class: SECTION, "aria-labelledby": "features-h",
            h2 { id: "features-h", class: H2, "What you get" }
            ul { class: "grid grid-cols-1 gap-4 md:grid-cols-2 lg:grid-cols-3",
                for (title, text) in FEATURES {
                    li { key: "{title}", class: "rounded-lg border border-border bg-card p-4 text-card-foreground",
                        h3 { class: "font-semibold", "{title}" }
                        p { class: "mt-1 text-sm", "{text}" }
                    }
                }
            }
        }

        section { class: SECTION, "aria-labelledby": "url-h",
            h2 { id: "url-h", class: H2, "Server URL" }
            p { class: "mb-2 max-w-prose", "Streamable HTTP, stateless JSON. Send requests with POST. Authentication: none." }
            CodeBlock { label: "MCP server URL", id: "mcp-url", code: SERVER_URL, copy: true }
        }

        section { class: SECTION, "aria-labelledby": "connect-h",
            h2 { id: "connect-h", class: H2, "Connect your client" }
            p { class: "mb-4 max-w-prose",
                "Menu names change from time to time. If a name below differs from what you see, look for the closest \"connector\", \"app\" or \"MCP server\" setting, "
                "or check the vendor's help page linked in each card."
            }
            ol { class: "grid grid-cols-1 gap-4 lg:grid-cols-2",
                ClientCard { id: "chatgpt", title: "ChatGPT",
                    ol { class: "steps",
                        li { "Open Settings, then Apps & Connectors (shown as \"Connectors\" in some versions)." }
                        li { "Turn on Developer mode under Advanced settings, if it is not on already." }
                        li { "Choose Create. Name it \"i love train\"." }
                        li { "Paste the server URL. Set authentication to None, then save." }
                        li { "In a chat, add the connector from the tools menu and ask about trains. Results show as cards." }
                    }
                    p { class: "mt-2 text-sm", ExternalLink { href: "https://developers.openai.com/api/docs/guides/developer-mode", class: "underline", "OpenAI: developer mode" } }
                }
                ClientCard { id: "claude", title: "Claude (web and desktop)",
                    ol { class: "steps",
                        li { "Open Settings, then Connectors." }
                        li { "Choose Add custom connector." }
                        li { "Name it \"i love train\" and paste the server URL. Leave any sign-in fields empty." }
                        li { "Enable the connector for a chat from the \"+\" menu, under Connectors." }
                    }
                    p { class: "mt-2 text-sm", "Team and Enterprise plans: an owner adds the connector first." }
                    p { class: "mt-2 text-sm", ExternalLink { href: "https://support.claude.com/en/articles/11175166-getting-started-with-custom-connectors-using-remote-mcp", class: "underline", "Claude help: custom connectors" } }
                }
                ClientCard { id: "claude-code", title: "Claude Code",
                    p { class: "mb-2 text-sm", "Run in a terminal:" }
                    CodeBlock { label: "Claude Code command", id: "cmd-claude-code", code: CLAUDE_CODE, copy: true }
                }
                ClientCard { id: "gemini-cli", title: "Gemini CLI",
                    p { class: "mb-2 text-sm", "Run in a terminal:" }
                    CodeBlock { label: "Gemini CLI command", id: "cmd-gemini", code: GEMINI, copy: true }
                }
                ClientCard { id: "codex", title: "OpenAI Codex CLI",
                    p { class: "mb-2 text-sm", "Run in a terminal:" }
                    CodeBlock { label: "Codex CLI commands", id: "cmd-codex", code: CODEX, copy: true }
                }
                ClientCard { id: "cursor-vscode", title: "Cursor and VS Code",
                    p { class: "mb-2 text-sm",
                        "Add this to your MCP settings file: "
                        code { class: "inline-code", ".cursor/mcp.json" }
                        " in Cursor, or "
                        code { class: "inline-code", ".vscode/mcp.json" }
                        " in VS Code (VS Code names the top-level key \"servers\" instead of \"mcpServers\")."
                    }
                    CodeBlock { label: "mcp.json snippet", id: "cmd-mcp-json", code: MCP_JSON, copy: true }
                }
                ClientCard { id: "mistral", title: "Mistral Le Chat",
                    ol { class: "steps",
                        li { "In Le Chat, open Connectors, then Add Connector." }
                        li { "Choose Custom MCP Connector." }
                        li { "Name it \"ilovetrain\", paste the server URL and choose Connect. No sign-in is needed." }
                    }
                }
                ClientCard { id: "responses-api", title: "OpenAI Responses API",
                    p { class: "mb-2 text-sm", "Add the server as a remote MCP tool in a " code { class: "inline-code", "/v1/responses" } " request body. OpenAI asks for approval by default, so set require_approval to never." }
                    CodeBlock { label: "Responses API request body", id: "cmd-responses", code: RESPONSES, copy: true }
                }
            }
        }

        section { class: SECTION, "aria-labelledby": "check-h",
            h2 { id: "check-h", class: H2, "Check the server" }
            p { class: "mb-2 max-w-prose", "Lists the tools. Needs no key." }
            CodeBlock { label: "curl command that lists the tools", id: "cmd-curl", code: CHECK_CURL, copy: true }
        }

        section { class: SECTION, "aria-labelledby": "tools-h",
            h2 { id: "tools-h", class: H2, "Tools" }
            div { class: "code-region", role: "region", tabindex: "0", "aria-labelledby": "tools-h",
                table { class: "docs-table",
                    caption { class: "sr-only", "MCP tools, what they do and their inputs" }
                    thead { tr {
                        th { scope: "col", "Tool" }
                        th { scope: "col", "What it does" }
                        th { scope: "col", "Inputs" }
                    } }
                    tbody {
                        for (name, text, inputs) in TOOLS {
                            tr { key: "{name}",
                                th { scope: "row", code { "{name}" } }
                                td { "{text}" }
                                td { "{inputs}" }
                            }
                        }
                    }
                }
            }
        }

        section { class: SECTION, "aria-labelledby": "res-h",
            h2 { id: "res-h", class: H2, "Resources" }
            p { class: "max-w-prose",
                code { class: "inline-code", "{RENDERER_URI}" }
                " (MIME type "
                code { class: "inline-code", "{RENDERER_MIME}" }
                ") is the card renderer that ChatGPT shows results with. Other clients ignore it and use the text and JSON results."
            }
        }

        section { class: SECTION, "aria-labelledby": "ep-h",
            h2 { id: "ep-h", class: H2, "Endpoints" }
            ul { class: "flex max-w-prose list-disc flex-col gap-2 pl-6",
                li { code { class: "inline-code", "POST /mcp" } ": MCP requests (JSON-RPC over Streamable HTTP)." }
                li { "Discovery: " code { class: "inline-code", "{DISCOVERY_URL}" } }
                li { "JSON API for the India timetable, under " code { class: "inline-code", "/api/v1/countries/in/..." } ":" }
            }
            div { class: "mt-2",
                CodeBlock { label: "India timetable JSON API paths", id: "cmd-api", code: API_EXAMPLES }
            }
        }

        section { class: SECTION, "aria-labelledby": "prompts-h",
            h2 { id: "prompts-h", class: H2, "Example prompts" }
            ul { class: "flex max-w-prose list-disc flex-col gap-2 pl-6",
                for p in PROMPTS {
                    li { key: "{p}", "{p}" }
                }
            }
        }

        section { class: SECTION, "aria-labelledby": "limits-h",
            h2 { id: "limits-h", class: H2, "Limits" }
            ul { class: "flex max-w-prose list-disc flex-col gap-2 pl-6",
                li { "This runs on a free plan. Heavy use may be rate limited." }
                li { "Prices are indicative. The final fare is set on the operator's website." }
                li { "The India timetable is a 2016 snapshot. Check with Indian Railways before you travel." }
            }
            p { class: "mt-4", "Something wrong or missing? " a { href: "/support?topic=mcp", class: "underline", "Tell us on the support page" } "." }
        }
    }
}

#[cfg(all(test, feature = "ssr"))]
mod tests {
    use super::*;

    fn html() -> String {
        dioxus::ssr::render_element(rsx! { DocsPage {} })
    }

    #[test]
    fn has_every_section_client_and_command() {
        let h = html();
        for needle in [
            "Connect i love train to your AI assistant", "https://anirab.com/mcp", "Streamable HTTP",
            "claude mcp add --transport http ilovetrain https://anirab.com/mcp",
            "gemini mcp add --transport http ilovetrain https://anirab.com/mcp",
            "codex mcp add ilovetrain --url https://anirab.com/mcp",
            "&quot;url&quot;: &quot;https://anirab.com/mcp&quot;", "require_approval", "server_label", "Add custom connector",
            "Custom MCP Connector", "Developer mode", "tools/list", "ui://train-atlas/renderer", "text/html;profile=mcp-app",
            "https://anirab.com/.well-known/mcp.json", "/api/v1/countries/in/", "5,208", "2016", "indicative",
        ] {
            assert!(h.contains(needle), "{needle}");
        }
        for (name, _, _) in TOOLS {
            assert!(h.contains(&format!("<code>{name}</code>")), "{name}");
        }
        for id in ["chatgpt", "claude", "claude-code", "gemini-cli", "codex", "cursor-vscode", "mistral", "responses-api"] {
            assert!(h.contains(&format!("data-client=\"{id}\"")), "{id}");
        }
    }

    #[test]
    fn code_is_in_labelled_focusable_regions_and_copy_needs_js() {
        let h = html();
        assert!(h.matches("role=\"region\"").count() >= 8, "{h}");
        assert!(h.contains("class=\"btn-secondary js-only\""), "copy button hidden without JS");
        assert!(h.contains("data-copy=\"mcp-url\""));
        assert!(!h.contains("style=") && !h.contains("<script") && !h.contains("<iframe"));
    }
}
