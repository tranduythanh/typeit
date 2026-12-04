'use strict';

const md = window.markdownit({html:false, linkify:true, typographer:false});
// Equation tags belong to MathJax; do not consume prose '(...)' after a math block.
for (const delimiters of ['dollars', 'brackets']) {
  texmath.rules[delimiters].block = texmath.rules[delimiters].block.filter(r => r.name !== 'math_block_eqno');
}
// The upstream environment rule omits starred AMS environments such as align*.
texmath.rules.beg_end.block[0].rex = /(\\begin\{([a-zA-Z]+\*?)\}[\s\S]+?\\end\{\2\})/gmy;
md.use(texmath, {
  delimiters:['dollars', 'brackets', 'beg_end'],
  engine:{renderToString(tex, options) {
    const escaped = md.utils.escapeHtml(tex);
    return options.displayMode ? `\\[${escaped}\\]` : `\\(${escaped}\\)`;
  }}
});
// Raw HTML is disabled; images cannot fetch remote tracking URLs or arbitrary files.
md.renderer.rules.image = (tokens, i) => `<span class="image-placeholder">[Image: ${md.utils.escapeHtml(tokens[i].content)}]</span>`;

// Markdown-it line ranges survive formatting and MathJax's DOM replacements.
md.core.ruler.after('block', 'typeit_source_map', state => {
  for (const token of state.tokens) {
    if (token.map && token.block && token.nesting !== -1) {
      token.attrSet('data-source-start', String(token.map[0]));
      token.attrSet('data-source-end', String(token.map[1]));
    }
  }
});
for (const name of ['math_block', 'code_block', 'fence']) {
  const render = md.renderer.rules[name];
  if (render) md.renderer.rules[name] = (tokens, i, ...args) => {
    const html = render(tokens, i, ...args), range = tokens[i].map;
    return range ? `<div data-source-start="${range[0]}" data-source-end="${range[1]}">${html}</div>` : html;
  };
}

const article = document.getElementById('article');
const status = document.getElementById('status');
let pending = null;
let rendering = false;
let revision = 0;

window.typeitRender = function(source, dark, sourceVersion) {
  document.documentElement.classList.toggle('dark', dark);
  pending = {source, version:sourceVersion, revision:++revision};
  if (!rendering) void renderPending();
  return null;
};

async function renderPending() {
  rendering = true;
  try {
    await MathJax.startup.promise;
    while (pending) {
      const update = pending;
      pending = null;
      status.textContent = 'Rendering…';
      document.body.dataset.renderState = 'rendering';
      const max = document.documentElement.scrollHeight - innerHeight;
      const fraction = max > 0 ? scrollY / max : 0;
      MathJax.typesetClear([article]);
      MathJax.texReset();
      // User-defined macros belong to this revision, never to the previous file/draft.
      await MathJax.tex2mmlPromise('\\begingroupSandbox');
      document.body.dataset.renderStage = 'markdown';
      article.innerHTML = md.render(update.source);
      document.body.dataset.renderStage = 'math';
      await MathJax.typesetPromise([article]);
      const errors = article.querySelectorAll('[data-mjx-error]').length;
      status.textContent = errors ? `${errors} math error${errors === 1 ? '' : 's'}` : '';
      document.body.dataset.renderState = 'ready';
      document.body.dataset.renderRevision = String(update.revision);
      document.body.dataset.mathErrors = String(errors);
      window.TypeitSync.ready(update.version, update.source.split(/\r\n|\r|\n/).length, fraction);
    }
  } catch (error) {
    status.textContent = `Preview error: ${error.message || error}`;
    document.body.dataset.renderState = 'error';
  } finally {
    rendering = false;
    if (pending) void renderPending();
  }
}
