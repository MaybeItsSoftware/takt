// Puts the last theme back before anything is drawn (src/ui/theme.ts keeps it).
try {
  const text = localStorage.getItem('takt.themeCss');
  if (text) {
    const sheet = document.createElement('style');
    sheet.id = 'takt-theme';
    sheet.textContent = text;
    document.head.append(sheet);
  }
} catch {
  // Drawn plain until the workspace opens.
}
