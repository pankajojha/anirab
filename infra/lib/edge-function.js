// CloudFront Function (viewer request): www -> apex redirect and index.html
// rewrite. Implemented in task 14.4.
function handler(event) {
  return event.request;
}

if (typeof module !== "undefined") {
  module.exports = { handler };
}
