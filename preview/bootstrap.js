'use strict';
window.typeitPreviewError = function(error) {
  const status = document.getElementById('status');
  if (status) status.textContent = 'Preview unavailable. Reopen typeit or reinstall its renderer.';
  document.body.dataset.renderState = 'error';
  console.error(error);
};
window.addEventListener('error', event => window.typeitPreviewError(event.message || 'Renderer asset failed to load'), true);
window.addEventListener('unhandledrejection', event => window.typeitPreviewError(event.reason));
