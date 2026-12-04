'use strict';
window.TypeitSync = (() => {
  const article = document.getElementById('article');
  let nodes = [], version = 0, lineCount = 1, ignoredY = null, queued = null;
  let highlighted = null, highlightTimer = 0;
  const anchor = () => Math.min(120, innerHeight * .25);
  const maxScroll = () => Math.max(0, document.documentElement.scrollHeight - innerHeight);
  function blocks() {
    return nodes.filter(n => n.isConnected).map(node => {
      const rect = node.getBoundingClientRect();
      return {node, start:Number(node.dataset.sourceStart), end:Number(node.dataset.sourceEnd), top:rect.top + scrollY, height:rect.height};
    }).filter(b => b.end > b.start && b.height > 0);
  }
  function atLine(line, all) {
    const covering = all.filter(b => b.start <= line && line < b.end);
    if (covering.length) return covering.sort((a,b) => (a.end-a.start)-(b.end-b.start) || a.height-b.height)[0];
    return all.reduce((best,b) => !best || Math.abs(b.start-line)<Math.abs(best.start-line) ? b : best, null);
  }
  function yAtLine(line, all) {
    const b = atLine(line, all);
    if (!b) return 0;
    if (line >= b.start && line < b.end) return b.top + b.height * (line-b.start)/(b.end-b.start);
    const before = all.filter(b => b.end <= line).sort((a,b) => b.end-a.end || b.top+b.height-a.top-a.height)[0];
    const after = all.filter(b => b.start > line).sort((a,b) => a.start-b.start || a.top-b.top)[0];
    if (before && after && after.start > before.end) {
      const bottom = before.top + before.height;
      return bottom + (after.top-bottom)*(line-before.end)/(after.start-before.end);
    }
    return line < b.start ? b.top : b.top + b.height;
  }
  function lineAtY(y, all) {
    const covering = all.filter(b => b.top <= y && y <= b.top+b.height).sort((a,b) => a.height-b.height || (a.end-a.start)-(b.end-b.start));
    if (covering.length) {
      const b = covering[0];
      return Math.min(lineCount, b.start + (b.end-b.start)*Math.max(0,Math.min(1,(y-b.top)/b.height)));
    }
    const before = all.filter(b => b.top+b.height < y).sort((a,b) => b.top+b.height-a.top-a.height)[0];
    const after = all.filter(b => b.top > y).sort((a,b) => a.top-b.top)[0];
    if (before && after && after.top > before.top+before.height) {
      return before.end + (after.start-before.end)*(y-before.top-before.height)/(after.top-before.top-before.height);
    }
    return before ? before.end : after ? after.start : 0;
  }
  function scroll(y) {
    scrollTo({top:Math.max(0, Math.min(maxScroll(), y)), behavior:'instant'});
    ignoredY = scrollY;
  }
  function flash(node) {
    clearTimeout(highlightTimer);
    highlighted?.classList.remove('source-linked');
    highlighted = node;
    node.classList.remove('source-linked');
    void node.offsetWidth;
    node.classList.add('source-linked');
    highlightTimer = setTimeout(() => { node.classList.remove('source-linked'); highlighted = null; }, 900);
  }
  function apply(request) {
    const all = blocks();
    const target = atLine(request.line, all);
    scroll(request.edge < 0 ? 0 : request.edge > 0 ? maxScroll() : yAtLine(request.line, all)-anchor());
    if (request.flash && target) flash(target.node);
  }
  window.typeitSyncTo = (line, edge, flash, sourceVersion) => {
    if (!Number.isFinite(line) || !Number.isSafeInteger(sourceVersion) || sourceVersion < version) return null;
    const request = {line,edge,flash,version:sourceVersion};
    if (document.body.dataset.renderState !== 'ready' || sourceVersion !== version) queued = request;
    else apply(request);
    return null;
  };
  function post(event) {
    window.webkit?.messageHandlers?.typeitSync?.postMessage(JSON.stringify({...event,version}));
  }
  // Scroll events already follow the browser's scroll updates. Do not wait for an
  // animation frame: WebKit can suspend those while the other pane owns focus.
  addEventListener('scroll', () => {
    if (document.body.dataset.renderState !== 'ready') return;
    if (ignoredY !== null && Math.abs(scrollY-ignoredY)<1) return;
    ignoredY = null;
    const max = maxScroll();
    post({kind:'scroll', line:lineAtY(scrollY+anchor(),blocks()), edge:scrollY<=.5 ? -1 : scrollY>=max-.5 ? 1 : 0});
  }, {passive:true});
  article.addEventListener('click', event => {
    if (document.body.dataset.renderState !== 'ready' || !getSelection().isCollapsed) return;
    let target = event.target;
    const link = target.closest('a');
    if (link) {
      const url = new URL(link.getAttribute('href'), location.href);
      if (url.href.split('#')[0] !== location.href.split('#')[0] || !url.hash) return;
      event.preventDefault();
      target = document.getElementById(decodeURIComponent(url.hash.slice(1))) || target;
    }
    const block = target.closest('[data-source-start]');
    if (!block) return;
    const start = Number(block.dataset.sourceStart), end = Number(block.dataset.sourceEnd);
    apply({line:start,edge:0,flash:true});
    post({kind:'click',start,end});
  });
  return {
    ready(sourceVersion, count, fraction) {
      version = sourceVersion; lineCount = count;
      nodes = [...article.querySelectorAll('[data-source-start]')];
      if (queued && queued.version === version) apply(queued);
      else scroll(fraction*maxScroll());
      if (queued?.version <= version) queued = null;
    }
  };
})();
