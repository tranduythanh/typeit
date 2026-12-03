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

const article = document.getElementById('article');
const status = document.getElementById('status');
let pending = null;
let rendering = false;
let revision = 0;

window.typeitRender = function(source, dark) {
  document.documentElement.classList.toggle('dark', dark);
  pending = {source, revision:++revision};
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
      scrollTo(0, fraction * Math.max(0, document.documentElement.scrollHeight - innerHeight));
    }
  } catch (error) {
    status.textContent = `Preview error: ${error.message || error}`;
    document.body.dataset.renderState = 'error';
  } finally {
    rendering = false;
    if (pending) void renderPending();
  }
}

// Handle equation references without navigating away from this local preview page.
article.addEventListener('click', event => {
  const link = event.target.closest('a');
  if (!link) return;
  const url = new URL(link.getAttribute('href'), location.href);
  if (url.href.split('#')[0] === location.href.split('#')[0] && url.hash) {
    event.preventDefault();
    document.getElementById(decodeURIComponent(url.hash.slice(1)))?.scrollIntoView({block:'center'});
  }
});
