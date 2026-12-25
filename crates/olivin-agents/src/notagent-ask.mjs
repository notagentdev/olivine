// Olivine's approval extension for notagent-lite. It asks before every tool that is not read-only.
// With "Edit freely", `edit` and `write` go through for a path inside the working folder; with "Auto" every tool does.
import { lstatSync, realpathSync } from 'node:fs';
import { basename, dirname, isAbsolute, join, relative, resolve, sep } from 'node:path';

// The native one: the system follows a link before a `..`, and the program's own file access does the same.
const realpath = realpathSync.native;

const READ = new Set(['read', 'grep', 'find', 'ls']);
const WRITE = new Set(['edit', 'write']);

// The real path, links followed; for a file that is not there yet, its nearest existing parent plus the rest.
// `null`: a link to nothing, or `..` in what is not there.
function real(file) {
  const names = [];
  let at = file;
  for (;;) {
    try {
      return join(realpath(at), ...names.reverse());
    } catch {
      try {
        lstatSync(at);
        return null; // a link that leads nowhere: writing would go through it
      } catch {}
    }
    const name = basename(at);
    const parent = dirname(at);
    if (name === '..' || name === '.' || parent === at) return null;
    names.push(name);
    at = parent;
  }
}

// Whether the program would write `path` inside `cwd`. The program takes the text as given (no `..` folding) and
// expands `~`, `@` and `file:` for a name that does not exist, so those never count as inside.
function inside(cwd, path, tool) {
  if (typeof path !== 'string' || path === '' || /^[~@]|^file:/i.test(path)) return false;
  if (process.platform === 'win32' && /^[\\/]/.test(path)) return false;
  const base = resolve(cwd);
  const file = isAbsolute(path) ? path : base + (base.endsWith(sep) ? '' : sep) + path;
  // An edit works on a file that is there: a name that is not found is looked for in other spellings.
  const target = tool === 'edit' ? safeReal(file) : real(file);
  const root = real(base);
  if (target === null || root === null) return false;
  const rel = relative(root, target);
  return rel === '' || (rel.split(sep)[0] !== '..' && !isAbsolute(rel));
}

function safeReal(file) {
  try {
    return realpath(file);
  } catch {
    return null;
  }
}

export default function (pi) {
  let mode = 'ask';
  pi.registerCommand('olivine-rights', {
    description: 'Olivine: rights',
    handler: async (args) => {
      const wanted = String(args ?? '').trim();
      mode = wanted === 'edit' || wanted === 'auto' ? wanted : 'ask';
    },
  });
  pi.on('tool_call', async (event, ctx) => {
    try {
      if (mode === 'auto' || READ.has(event.toolName)) return;
      if (mode === 'edit' && WRITE.has(event.toolName) && inside(ctx.cwd || process.cwd(), event.input?.path, event.toolName)) return;
      const message = JSON.stringify({ id: event.toolCallId, tool: event.toolName, input: event.input });
      if ((await ctx.ui.confirm('olivine-approval', message)) === true) return;
    } catch {}
    return { block: true, reason: 'The user refused this.' };
  });
}
