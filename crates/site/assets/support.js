// Prefills the support form from the link that led here:
//   /support?topic=data-correction&train=rajdhani-express[&page=/train/x]
// and the referring page path. External file (CSP forbids inline scripts).
// The form works without this script; it only saves typing.
(function () {
  var form = document.querySelector("[data-support-form]");
  if (!form) return;
  var params = new URLSearchParams(window.location.search);

  var topic = form.elements["topic"];
  var t = params.get("topic");
  if (topic && t) {
    for (var i = 0; i < topic.options.length; i++) {
      if (topic.options[i].value === t) topic.value = t;
    }
  }

  var train = form.elements["train"];
  var tr = params.get("train");
  if (train && tr) train.value = tr.trim().slice(0, 50);

  // Page the visitor came from: ?page= wins, else the same-origin referrer path.
  var page = form.elements["page"];
  var path = params.get("page");
  if (!path && document.referrer) {
    try {
      var ref = new URL(document.referrer);
      if (ref.origin === window.location.origin) path = ref.pathname;
    } catch (e) {}
  }
  if (page && path && path.charAt(0) === "/" && path.charAt(1) !== "/") page.value = path.slice(0, 200);
})();
