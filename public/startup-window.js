// Marks the main window on Windows: it starts in the colour of the last run, see index.html.
try {
  if (window.__TAURI_INTERNALS__.metadata.currentWindow.label === 'main' && navigator.userAgent.includes('Windows')) {
    document.documentElement.setAttribute('data-startup-colour', '');
  }
}
catch {}
