// Loaded synchronously in <head>, so the page never paints in the wrong theme.
(function () {
  var KEY = "devflow-theme";
  var system = window.matchMedia("(prefers-color-scheme: dark)");
  var choice = "system";
  try {
    var stored = window.localStorage.getItem(KEY);
    if (stored === "light" || stored === "dark") choice = stored;
  } catch {}

  function apply() {
    var dark = choice === "dark" || (choice === "system" && system.matches);
    window.document.documentElement.classList.toggle("dark", dark);
  }

  system.addEventListener("change", apply);
  // Back after sign-out must not show the page as it was left, so a restored page loads again.
  window.addEventListener("pageshow", function (event) {
    if (event.persisted) window.location.reload();
  });
  window.devflowTheme = {
    get: function () {
      return choice;
    },
    set: function (value) {
      choice = value;
      try {
        window.localStorage.setItem(KEY, value);
      } catch {}
      apply();
    },
  };
  apply();
})();
