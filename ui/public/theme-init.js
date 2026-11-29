// Pre-paint theme resolution (mirrors src/lib/theme.ts); a classic script so CSP 'self' allows it.
(function () {
  var preference = null;
  try {
    preference = localStorage.getItem("shepherd-theme");
  } catch {}
  var dark =
    preference === "dark" ||
    (preference !== "light" &&
      window.matchMedia &&
      window.matchMedia("(prefers-color-scheme: dark)").matches);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
})();
