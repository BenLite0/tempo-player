// Applies the colour theme before the page draws, so Tempo doesn't flash the default colours.
// The real setting lives in Tempo's settings; this copy is just for the first paint.
try {
  const t = localStorage.getItem('tempo.theme');
  if (t && t !== 'ember-dark') document.documentElement.dataset.theme = t;
} catch {}
