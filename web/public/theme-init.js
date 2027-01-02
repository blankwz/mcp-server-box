(function () {
  try {
    var m = localStorage.getItem('mcp_console_theme') || 'system';
    var dark =
      m === 'dark' ||
      (m === 'system' &&
        window.matchMedia &&
        window.matchMedia('(prefers-color-scheme: dark)').matches);
    var t = dark ? 'dark' : 'light';
    document.documentElement.setAttribute('data-theme', t);
    document.documentElement.style.colorScheme = t;
    document.documentElement.style.backgroundColor = dark ? '#0e0f11' : '#f6f7f9';
    var meta = document.querySelector('meta[name="theme-color"]');
    if (meta) meta.setAttribute('content', dark ? '#0e0f11' : '#f6f7f9');
  } catch (e) {}
})();
