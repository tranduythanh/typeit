/* All scripts and SVG font data resolve inside the signed application bundle. */
window.MathJax = {
  loader: {
    failed: error => window.typeitPreviewError(error),
    paths: {
      mathjax: new URL('vendor/mathjax', location.href).href,
      fonts: new URL('vendor/fonts', location.href).href
    },
    load: ['[tex]/mathtools', '[tex]/physics', '[tex]/begingroup', 'ui/safe', 'a11y/assistive-mml']
  },
  tex: {
    inlineMath: [['\\(', '\\)']], displayMath: [['\\[', '\\]']],
    processEnvironments: true, processRefs: true, tags: 'ams',
    packages: {'[+]': ['mathtools', 'physics', 'begingroup']},
    maxBuffer: 65536, maxMacros: 10000
  },
  output: {fontPath: '[fonts]/%%FONT%%-font'},
  svg: {fontCache: 'local'},
  options: {
    enableMenu: false, enableExplorer: false, enableEnrichment: false,
    enableSpeech: false, enableBraille: false, enableAssistiveMml: true,
    menuOptions: {settings: {speech:false, braille:false, enrich:false, collapsible:false, assistiveMml:true}},
    safeOptions: {allow: {URLs: 'safe', classes: 'safe', cssIDs: 'safe', styles: 'safe'}}
  },
  startup: {typeset: false}
};
