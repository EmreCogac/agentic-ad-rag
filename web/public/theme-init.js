// Applies the saved theme before first paint to avoid a flash. Kept as an
// external file so the Content-Security-Policy can forbid inline scripts.
try {
  var saved = localStorage.getItem('theme');
  document.documentElement.setAttribute('data-theme', saved === 'light' || saved === 'dark' ? saved : 'dark');
} catch (error) {
  // Storage unavailable: keep the default theme from index.html.
}
