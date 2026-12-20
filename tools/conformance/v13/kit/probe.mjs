import { createTheme, loadedTheme, loadTheme, THEME_NAMES } from '@mermaid-js/core/theme';
import { themePads } from '@mermaid-js/shared/shapes/kit';
console.log(THEME_NAMES);
const t = loadedTheme?.('default') ?? await loadTheme('default');
console.log(typeof t, Object.keys(t).slice(0,10));
const th = createTheme(t, {});
console.log(themePads(th, 8));
