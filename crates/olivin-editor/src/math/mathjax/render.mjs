// Offline MathJax for commands outside the native typesetter's vocabulary.
// No dynamic loader, extensions that load resources, or embedded HTML.
import { mathjax } from '@mathjax/src/js/mathjax.js';
import { TeX } from '@mathjax/src/js/input/tex.js';
import { SVG } from '@mathjax/src/js/output/svg.js';
import { SvgMaction } from '@mathjax/src/js/output/svg/Wrappers/maction.js';
import { liteAdaptor } from '@mathjax/src/js/adaptors/liteAdaptor.js';
import { RegisterHTMLHandler } from '@mathjax/src/js/handlers/html.js';
import { MathJaxNewcmFont } from '@mathjax/mathjax-newcm-font/js/svg.js';
import { MathJaxBboldxFontExtension } from '@mathjax/mathjax-bboldx-font-extension/mjs/svg.js';
import { MathJaxBbmFontExtension } from '@mathjax/mathjax-bbm-font-extension/mjs/svg.js';
import { MathJaxDsfontFontExtension } from '@mathjax/mathjax-dsfont-font-extension/mjs/svg.js';
import { MathJaxMhchemFontExtension } from '@mathjax/mathjax-mhchem-font-extension/mjs/svg.js';
import { CommandMap } from '@mathjax/src/js/input/tex/TokenMap.js';
import { Configuration } from '@mathjax/src/js/input/tex/Configuration.js';
import { packages } from './extensions.mjs';

// Accept the text blackboard symbols in both modes. Keep the original text
// handlers in text mode, where they also select the surrounding font.
Configuration.create('inline-bboldx', {handler: {macro: [
  'text-bboldx-mathchar0miNormal', 'text-bboldx-delimiterNormal',
  'text-bboldx-mathchar0miBold', 'text-bboldx-delimiterBold',
]}});
packages.push('inline-bboldx');
// Package requests can name only the extensions already in this bundle.
new CommandMap('bundled-only', {
  require(parser, name) {
    const requested = parser.GetArgument(name).trim();
    if (!packages.includes(requested)) throw Error('Package unavailable');
  },
});
Configuration.create('bundled-only', {handler: {macro: ['bundled-only']}});
packages.push('bundled-only');
const macros = {
  textbb: ['\\text{\\textbb{#1}}', 1], textbfbb: ['\\text{\\textbfbb{#1}}', 1],
  itextbb: '\\txtbbdotlessi', jtextbb: '\\txtbbdotlessj',
  itextbfbb: '\\txtbfbbdotlessi', jtextbfbb: '\\txtbfbbdotlessj',
};
// The SVG is a static picture. Typeset the selected alternative of an
// action without installing browser event listeners in the lite adaptor.
SvgMaction.actions.clear();
const adaptor = liteAdaptor();
RegisterHTMLHandler(adaptor);
for (const extension of [MathJaxBboldxFontExtension, MathJaxBbmFontExtension,
  MathJaxDsfontFontExtension, MathJaxMhchemFontExtension]) {
  MathJaxNewcmFont.addExtension(extension);
}
// Synchronous, built-in fonts only. A missing range must not enqueue a
// rejected promise, or try to resolve a module from the host.
const font = new MathJaxNewcmFont();
for (const file of Object.values(MathJaxNewcmFont.dynamicFiles)) {
  file.setup(font);
}
font.loadDynamicFile = () => { throw Error('Font range unavailable'); };
function fail(_context, error) { throw error; }
globalThis.render = (source, display) => {
  // A new parser per formula keeps user macros and options out of other notes.
  const input = new TeX({
    packages, macros, maxBuffer: 65536, formatError: fail,
    setoptions: {
      allowPackageDefault: true, allowOptionsDefault: false,
      allowOptions: {bboldx: {bfbb: true, light: true}},
      filterValue(_parser, _package, _option, value) {
        if (value === 'true' || value === true) return true;
        if (value === 'false' || value === false) return false;
        throw Error('Expected boolean font option');
      },
    },
  });
  const output = new SVG({fontData: font, fontCache: 'none'});
  const doc = mathjax.document('', {
    InputJax: input, OutputJax: output,
    compileError: (_doc, _math, error) => { throw error; },
    typesetError: (_doc, _math, error) => { throw error; },
  });
  const result = doc.convert(source, { display });
  const svg = adaptor.firstChild(result);
  if (!svg || adaptor.kind(svg) !== 'svg') throw Error('Missing formula');
  const box = adaptor.getAttribute(svg, 'viewBox').split(/\s+/).map(Number);
  const rows = [];
  const body = geometry(svg, rows, -box[1], 0);
  if (body.length > 4194304) throw Error('Formula too large');
  const under = [];
  if (rows.length === 0) return {box, body, rows, under, expanded: ''};
  const expanded = geometry(svg, [], -box[1], 0, under);
  while (under.length < rows.length) under.push(box[3]);
  return {box, body, rows, under, expanded};
};

// Preserve vector geometry only. The output is also used in exported SVGs.
// Never copy note contents, links, event attributes, foreign objects or styles.
const elements = new Set(['svg', 'g', 'path', 'rect', 'circle', 'ellipse', 'line', 'polygon', 'polyline']);
const attributes = new Set(['viewBox', 'transform', 'd', 'points', 'x', 'y', 'x1', 'y1', 'x2', 'y2',
  'width', 'height', 'cx', 'cy', 'r', 'rx', 'ry', 'stroke-width', 'stroke-dasharray',
  'stroke-linecap', 'stroke-linejoin', 'fill-rule']);
function geometry(node, rows, baseline, depth, under) {
  if (depth > 128) throw Error('Excessive nesting');
  let body = '';
  let previousTag = false;
  let previousY = 0;
  let shift = 0;
  for (const child of adaptor.childNodes(node)) {
    const tag = adaptor.kind(child);
    if (tag === 'title') continue;
    if (tag === 'a') {
      // A linked equation retains its visual content, never its URL.
      body += geometry(child, rows, baseline, depth + 1, under);
      continue;
    }
    if (!elements.has(tag) || adaptor.getAttribute(child, 'data-mml-node') === 'merror') {
      throw Error('Unsupported glyph or element');
    }
    const transform = adaptor.getAttribute(child, 'transform') || '';
    const translation = /^translate\([-\d.]+,\s*([-\d.]+)\)/.exec(transform);
    const y = baseline - (translation ? Number(translation[1]) : 0);
    if (adaptor.getAttribute(child, 'fill') === '#010203' &&
        adaptor.getAttribute(child, 'data-latex') === '\\textcolor[RGB]{1,2,3}{\\hspace{0em}}') {
      rows.push(y);
    }
    const isRow = under && adaptor.getAttribute(child, 'data-mml-node') === 'mtr';
    if (isRow && previousTag) {
      under.push((previousY + y) / 2);
      shift += 1200;
    }
    const before = rows.length;
    if (isRow && shift) body += '<g transform="translate(0,-' + shift + ')">';
    body += '<' + tag;
    // Standalone SVG has no MathJax stylesheet. Materialize the table
    // borders (including inference rules) without importing arbitrary CSS.
    if ((tag === 'line' && adaptor.hasAttribute(child, 'data-line')) ||
        (tag === 'rect' && adaptor.hasAttribute(child, 'data-frame'))) {
      body += ' stroke-width="70" fill="none"';
      const style = adaptor.getAttribute(child, 'class');
      if (style === 'mjx-dashed') body += ' stroke-dasharray="140"';
      if (style === 'mjx-dotted') body += ' stroke-dasharray="0,140" stroke-linecap="round"';
    }
    for (const {name, value} of adaptor.allAttributes(child)) {
      if (attributes.has(name) && /^[a-zA-Z0-9., +()-]+$/.test(value)) {
        body += ' ' + name + '="' + value + '"';
      } else if (name === 'stroke' || name === 'fill') {
        body += ' ' + name + '="' + (value === 'none' ? 'none' : 'currentColor') + '"';
      }
    }
    body += '>' + geometry(child, rows, y, depth + 1, isRow ? undefined : under) + '</' + tag + '>';
    if (isRow) {
      previousTag = rows.length > before;
      previousY = y;
      if (shift) body += '</g>';
    }
    if (body.length > 4194304) throw Error('Formula too large');
  }
  return body;
}
