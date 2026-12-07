// Windows main window: starts in the colour of the last run, see index.html.
try {
  if (window.__TAURI_INTERNALS__.metadata.currentWindow.label === 'main' && navigator.userAgent.includes('Windows')) {
    const root = document.documentElement;
    root.classList.add('vela-starting');

    // A stalled start must not leave the UI hidden
    setTimeout(() => {
      if (document.getElementById('app-splash')) {
        root.classList.remove('vela-starting');
      }
    }, 10000);
  }
}
catch {}
