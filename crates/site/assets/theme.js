// Theme picker. Classic script, loaded in <head> without defer so the saved
// theme is applied before the first paint (no flash). External file because
// the CSP forbids inline scripts. Purple is the default when nothing is saved
// or storage is unavailable.
(function () {
  var THEMES = ["purple", "midnight", "light", "teal", "sunset"];
  var KEY = "theme";
  var root = document.documentElement;

  function saved() {
    try {
      var v = window.localStorage.getItem(KEY);
      return THEMES.indexOf(v) >= 0 ? v : null;
    } catch (e) {
      return null;
    }
  }

  function apply(theme) {
    root.setAttribute("data-theme", theme);
  }

  root.className = root.className.replace(/(^|\s)no-js(\s|$)/, " js ").trim() || "js";
  apply(saved() || "purple");

  document.addEventListener("DOMContentLoaded", function () {
    var radios = document.querySelectorAll("input[data-theme-option]");
    function sync(theme) {
      for (var i = 0; i < radios.length; i++) radios[i].checked = radios[i].value === theme;
    }
    sync(root.getAttribute("data-theme"));
    for (var i = 0; i < radios.length; i++) {
      radios[i].addEventListener("change", function (e) {
        var theme = e.target.value;
        if (THEMES.indexOf(theme) < 0) return;
        apply(theme);
        sync(theme);
        try {
          window.localStorage.setItem(KEY, theme);
        } catch (err) {
          /* storage blocked: the choice still applies to this page view */
        }
      });
    }
  });
})();
