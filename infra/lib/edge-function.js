// CloudFront Function (cloudfront-js-2.0, viewer request) for the default
// behavior of the anirab.com distribution (Req 13.5).
//
//  1. Host www.anirab.com (any case) -> 301 to https://anirab.com{uri}{?query}.
//  2. Directory paths ("/foo/") -> "/foo/index.html"; extension-less paths
//     ("/country/jp") -> "/country/jp/index.html". "/" is left alone
//     (defaultRootObject serves index.html). Paths whose last segment has an
//     extension ("/data/prices.json", "/assets/x.wasm") are left alone.
//  3. "/mcp*" (the same pattern as the MCP cache behavior) is never redirected
//     or rewritten. The function is attached only to the default behavior, so
//     this is a belt-and-braces guard.
//
// Query string encoding: CloudFront passes query keys and values to the
// function as they arrived from the viewer (still percent-encoded), so the
// redirect concatenates them verbatim without encoding or decoding again.
// Parameter order follows the object's key order; repeated keys are expanded
// from `multiValue` in their original order. A bare key ("?flag") is emitted
// as "flag=" because the event object cannot distinguish it from "flag=".
//
// Module shape: the cloudfront-js-2.0 runtime has no module system and calls
// the top-level `handler`. Tests load this file with require(), so the export
// block at the bottom is wrapped in the CF-EXPORTS markers. site-stack.ts
// strips everything between the markers before deploying (see
// `loadEdgeFunctionCode`), so the deployed code never references `module`.

var APEX_HOST = "anirab.com";
var WWW_HOST = "www.anirab.com";

function buildQueryString(querystring) {
  if (!querystring || typeof querystring !== "object") {
    return "";
  }
  var parts = [];
  var keys = Object.keys(querystring);
  for (var i = 0; i < keys.length; i++) {
    var key = keys[i];
    var entry = querystring[key];
    if (entry && entry.multiValue && entry.multiValue.length > 0) {
      for (var j = 0; j < entry.multiValue.length; j++) {
        parts.push(key + "=" + entry.multiValue[j].value);
      }
    } else {
      parts.push(key + "=" + (entry && entry.value !== undefined ? entry.value : ""));
    }
  }
  return parts.join("&");
}

function isMcpPath(uri) {
  return uri.indexOf("/mcp") === 0;
}

function rewriteUri(uri) {
  if (uri === "" || uri === "/") {
    return uri;
  }
  if (uri.charAt(uri.length - 1) === "/") {
    return uri + "index.html";
  }
  var lastSegment = uri.substring(uri.lastIndexOf("/") + 1);
  if (lastSegment.indexOf(".") === -1) {
    return uri + "/index.html";
  }
  return uri;
}

function handleRequest(event) {
  var request = event.request;
  var uri = request.uri || "/";

  if (isMcpPath(uri)) {
    return request;
  }

  var hostHeader = request.headers && request.headers.host;
  var host = hostHeader && hostHeader.value ? hostHeader.value.toLowerCase() : "";
  if (host === WWW_HOST) {
    var query = buildQueryString(request.querystring);
    return {
      statusCode: 301,
      statusDescription: "Moved Permanently",
      headers: {
        location: { value: "https://" + APEX_HOST + uri + (query ? "?" + query : "") },
      },
    };
  }

  request.uri = rewriteUri(uri);
  return request;
}

function handler(event) {
  return handleRequest(event);
}

// CF-EXPORTS-START
if (typeof module !== "undefined") {
  module.exports = { handler: handler, handleRequest: handleRequest, buildQueryString: buildQueryString, rewriteUri: rewriteUri };
}
// CF-EXPORTS-END
