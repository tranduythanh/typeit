//! Exercise the actual offline WKWebView renderer, without touching a writing session.
#[path = "../src/preview.rs"]
mod preview;
use objc2::{MainThreadOnly, rc::Retained};
use objc2_app_kit::{NSApplication, NSBackingStoreType, NSView, NSWindow, NSWindowStyleMask};
use objc2_foundation::{MainThreadMarker, NSDate, NSRunLoop, NSString};
use objc2_web_kit::WKWebView;
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

fn evaluate(web: &WKWebView, script: &str) -> Result<String, String> {
    let result = Rc::new(RefCell::new(None));
    let output = result.clone();
    let block = block2::RcBlock::new(
        move |value: *mut objc2::runtime::AnyObject, error: *mut objc2_foundation::NSError| {
            let answer = if !error.is_null() {
                Err(unsafe { &*error }.localizedDescription().to_string())
            } else if value.is_null() {
                Ok(String::new())
            } else {
                Ok(unsafe { &*value }
                    .downcast_ref::<NSString>()
                    .map(|s| s.to_string())
                    .unwrap_or_default())
            };
            *output.borrow_mut() = Some(answer);
        },
    );
    unsafe {
        web.evaluateJavaScript_completionHandler(&NSString::from_str(script), Some(&block));
    }
    let deadline = Instant::now() + Duration::from_secs(15);
    while result.borrow().is_none() {
        assert!(Instant::now() < deadline, "WebKit evaluation timed out");
        NSRunLoop::mainRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.02));
    }
    result.borrow_mut().take().unwrap()
}

fn wait_for(web: &WKWebView, condition: &str) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if evaluate(web, &format!("String(Boolean({condition}))"))
            .ok()
            .as_deref()
            == Some("true")
        {
            return;
        }
        assert!(Instant::now() < deadline, "Preview timed out: {}", evaluate(web, "JSON.stringify({state:document.body?.dataset,status:document.querySelector('#status')?.textContent, resources:performance.getEntriesByType('resource').map(r=>r.name), errors:window.testErrors, opts:MathJax.startup.document && {speech:MathJax.startup.document.options.enableSpeech,braille:MathJax.startup.document.options.enableBraille,enrich:MathJax.startup.document.options.enableEnrichment,menu:MathJax.startup.document.options.menuOptions?.settings}})").unwrap_or_default());
        NSRunLoop::mainRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.02));
    }
}

fn main() {
    let mtm = MainThreadMarker::new().unwrap();
    let _app = NSApplication::sharedApplication(mtm);
    let ui = preview::Ui::new(mtm, None);
    // A hidden native window gives WebKit a real layout viewport.
    let window: Retained<NSWindow> = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            objc2_foundation::NSRect::new(
                objc2_foundation::NSPoint::ZERO,
                objc2_foundation::NSSize::new(700.0, 900.0),
            ),
            NSWindowStyleMask::Titled,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    unsafe {
        window.setReleasedWhenClosed(false);
    }
    window.setContentView(Some(&ui.web));
    NSView::setFrameSize(&ui.web, objc2_foundation::NSSize::new(700.0, 900.0));
    ui.load();
    wait_for(
        &ui.web,
        "typeof window.typeitRender === 'function' && MathJax.startup.document",
    );
    ui.loaded();
    evaluate(&ui.web, "window.testErrors=[];window.addEventListener('securitypolicyviolation',e=>testErrors.push(e.violatedDirective+': '+e.blockedURI));window.addEventListener('error',e=>testErrors.push(e.message+':'+e.filename+':'+e.lineno));const warn=console.warn;console.warn=(...args)=>{testErrors.push(args.map(String).join(' '));warn(...args)};'ok'").unwrap();
    let fixture = include_str!("fixtures/math.md");
    ui.update("Simple $x$".into(), false);
    wait_for(&ui.web, "document.body.dataset.renderState === 'ready'");
    ui.update(fixture.into(), false);
    wait_for(
        &ui.web,
        "document.body.dataset.renderRevision === '2' && document.body.dataset.renderState === 'ready'",
    );
    let snapshot = evaluate(&ui.web, r#"JSON.stringify({errors:document.body.dataset.mathErrors, count:document.querySelectorAll('mjx-container').length, labels:MathJax.startup.document.inputJax[0].parseOptions.tags.allLabels, table:!!document.querySelector('table'), code:document.querySelector('pre code').textContent, links:[...document.querySelectorAll('a')].map(a=>a.getAttribute('href')), status:document.querySelector('#status').textContent})"#).unwrap();
    let data: serde_json::Value = serde_json::from_str(&snapshot).unwrap();
    assert_eq!(data["errors"], "0", "{snapshot}");
    assert!(data["count"].as_u64().unwrap() >= 9, "{snapshot}");
    assert_eq!(data["labels"]["eq:matrix"]["tag"], "1", "{snapshot}");
    assert_eq!(data["labels"]["eq:align"]["tag"], "2", "{snapshot}");
    assert_eq!(data["table"], true);
    assert!(data["code"].as_str().unwrap().contains("$$not math$$"));
    assert!(
        data["links"]
            .as_array()
            .unwrap()
            .iter()
            .any(|link| link.as_str().unwrap().contains("eq%3Amatrix")),
        "{snapshot}"
    );
    // A new revision resets labels and numbers, rather than reporting duplicate labels.
    ui.update(format!("{fixture}\nUpdated."), true);
    wait_for(
        &ui.web,
        "document.body.dataset.renderRevision === '3' && document.body.dataset.renderState === 'ready'",
    );
    assert_eq!(evaluate(&ui.web, "String(MathJax.startup.document.inputJax[0].parseOptions.tags.allLabels['eq:matrix'].tag)").unwrap(), "1");
    assert_eq!(
        evaluate(&ui.web, "String(document.body.dataset.mathErrors)").unwrap(),
        "0"
    );
    assert_eq!(
        evaluate(
            &ui.web,
            "String(document.documentElement.classList.contains('dark'))"
        )
        .unwrap(),
        "true"
    );
    // Coalesce rapid updates; only the latest source should remain visible.
    ui.update("Old draft $x$".into(), false);
    ui.update("Latest draft $y$".into(), false);
    wait_for(
        &ui.web,
        "document.body.dataset.renderRevision === '5' && document.body.dataset.renderState === 'ready'",
    );
    assert_eq!(
        evaluate(
            &ui.web,
            "String(document.querySelector('#article').textContent.includes('Latest draft'))"
        )
        .unwrap(),
        "true"
    );
    assert_eq!(
        evaluate(
            &ui.web,
            r#"String(MathJax.tex2mml('\\vect{v}').includes('\\vect'))"#
        )
        .unwrap(),
        "true",
        "Macros must not leak from a previous revision"
    );
    // Untrusted Markdown must not become executable HTML or load an image.
    ui.update("<script>window.typeitInjected=true</script>\n\n![tracking](https://example.invalid/pixel)\n\n$\\href{javascript:alert(1)}{bad}$".into(), false);
    wait_for(
        &ui.web,
        "document.body.dataset.renderRevision === '6' && document.body.dataset.renderState === 'ready'",
    );
    assert_eq!(evaluate(&ui.web, "JSON.stringify({injected:!!window.typeitInjected,images:document.querySelectorAll('#article img').length,badLinks:document.querySelectorAll('#article a[href^=\"javascript:\"]').length})").unwrap(), "{\"injected\":false,\"images\":0,\"badLinks\":0}");
    println!(
        "WebKit Markdown: nested matrices, AMS, forward/back references, numbering reset, live updates, themes, literal code and safe HTML passed."
    );
}
