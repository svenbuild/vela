// Windows main window: starts in the colour of the last run, see index.html.
try {
  if (window.__TAURI_INTERNALS__.metadata.currentWindow.label === 'main' && navigator.userAgent.includes('Windows')) {
    document.documentElement.classList.add('vela-starting');
  }
}
catch {}
