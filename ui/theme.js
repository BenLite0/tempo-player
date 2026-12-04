// Applies the colour theme and the kind of title bar before the page draws, so Tempo doesn't
// flash the defaults. The real settings live in Tempo's settings; these copies are for the first paint.
try {
  const t = localStorage.getItem('tempo.theme');
  if (t && t !== 'ember-dark') document.documentElement.dataset.theme = t;
  // "frameless" (Windows, Linux: Tempo draws the whole bar), "mac" (traffic lights over Tempo's
  // bar) or "system" (the system's title bar).
  const bar = localStorage.getItem('tempo.titlebar') || (/Mac/.test(navigator.platform) ? 'mac' : 'frameless');
  if (bar !== 'system') document.documentElement.classList.add(`tb-${bar}`);
} catch {}
