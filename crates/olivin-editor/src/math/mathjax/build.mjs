import { build } from 'esbuild';
import { readdirSync, writeFileSync } from 'node:fs';
import { gzipSync } from 'node:zlib';
const packages = [
  'base', 'ams', 'amscd', 'newcommand', 'textmacros', 'action', 'begingroup', 'bbm', 'bboldx', 'bbox',
  'boldsymbol', 'braket', 'bussproofs', 'cancel', 'cases', 'configmacros', 'centernot', 'color',
  'colortbl', 'dsfont', 'empheq', 'enclose', 'extpfeil', 'gensymb', 'html', 'mathtools',
  'mhchem', 'physics', 'setoptions', 'textcomp', 'unicode', 'units', 'upgreek', 'verb'
];
const imports = packages.map(name => {
  const dir = '@mathjax/src/mjs/input/tex/' + name;
  const file = readdirSync('node_modules/' + dir).find(f => f.endsWith('Configuration.js'));
  return "import '" + dir + '/' + file + "';";
});
for (const name of ['double-struck', 'accents', 'math', 'arrows', 'marrows', 'mshapes',
  'symbols', 'symbols-b-i', 'variants', 'sans-serif',
  'latin', 'shapes', 'PUA', 'monospace', 'script', 'fraktur']) {
  imports.push("import '@mathjax/mathjax-newcm-font/mjs/svg/dynamic/" + name + ".js';");
}
const contents = imports.join('\n') + '\nexport const packages = ' + JSON.stringify(packages);
const result = await build({
  entryPoints: ['render.mjs'], bundle: true, minify: true, write: false, platform: 'neutral',
  target: 'es2022', format: 'iife', plugins: [{
    name: 'extensions',
    setup(build) {
      build.onResolve({filter: /^\.\/extensions\.mjs$/}, () => ({path: 'extensions', namespace: 'local'}));
      build.onLoad({filter: /.*/, namespace: 'local'}, () => ({contents, resolveDir: process.cwd()}));
    }
  }]
});
writeFileSync('mathjax.js.gz', gzipSync(result.outputFiles[0].contents, {level: 9}));
