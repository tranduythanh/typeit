//! Exercise the actual offline WKWebView renderer, without touching a writing session.
#[path = "../src/preview.rs"]
mod preview;
#[allow(dead_code)]
#[path = "../src/scroll_sync.rs"]
mod scroll_sync;
use objc2::{
    DefinedClass, MainThreadOnly, define_class, msg_send, rc::Retained, runtime::ProtocolObject,
};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSFont, NSScrollView, NSTextView, NSView, NSWindow,
    NSWindowStyleMask,
};
use objc2_foundation::{
    MainThreadMarker, NSDate, NSObject, NSObjectProtocol, NSPoint, NSRect, NSRunLoop, NSSize,
    NSString, ns_string,
};
use objc2_web_kit::{WKScriptMessage, WKScriptMessageHandler, WKUserContentController, WKWebView};
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = RefCell<Vec<String>>]
    struct Recorder;
    unsafe impl NSObjectProtocol for Recorder {}
    unsafe impl WKScriptMessageHandler for Recorder {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn receive(&self, _: &WKUserContentController, message: &WKScriptMessage) {
            if let Some(body) = unsafe { message.body() }.downcast_ref::<NSString>() {
                self.ivars().borrow_mut().push(body.to_string());
            }
        }
    }
);

fn pump(seconds: f64) {
    let until = Instant::now() + Duration::from_secs_f64(seconds);
    while Instant::now() < until {
        NSRunLoop::mainRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.01));
    }
}

fn message(recorder: &Recorder, map: &scroll_sync::SourceMap) -> scroll_sync::PreviewEvent {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let raw = std::mem::take(&mut *recorder.ivars().borrow_mut());
        for data in raw.iter().rev() {
            if let Some(event) = map.event(data) {
                return event;
            }
            eprintln!(
                "Rejected bridge event {data}, expected version {}",
                map.version
            );
        }
        assert!(
            Instant::now() < deadline,
            "Expected preview-to-native bridge message"
        );
        pump(0.02);
    }
}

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
    let recorder = Recorder::alloc(mtm).set_ivars(RefCell::new(Vec::new()));
    let recorder: Retained<Recorder> = unsafe { msg_send![super(recorder), init] };
    let ui = preview::Ui::new(mtm, None, Some(ProtocolObject::from_ref(&*recorder)));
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

    // Source maps must survive headings, wrap, lists, code, and tall math blocks.
    let mut long = String::new();
    let mut target_line = 0;
    for i in 0..24 {
        if i == 12 {
            target_line = long.lines().count();
        }
        long.push_str(&format!("## Section {i}\n\n{}\n\n- First item\n- Second item\n  - Nested item\n\n```txt\nline 1\nline 2\nline 3\n```\n\n", "Tiếng Việt 🙂 and a long paragraph that wraps differently in each pane. ".repeat(8)));
        if i % 4 == 0 {
            long.push_str("$$\n\\begin{pmatrix}1 & 2 \\\\ 3 & 4\\end{pmatrix}\n$$\n\n");
        }
    }
    ui.update(long.clone(), false);
    ui.sync_to(target_line as f64, 0, true);
    wait_for(
        &ui.web,
        "document.body.dataset.renderRevision === '7' && document.body.dataset.renderState === 'ready'",
    );
    let linked: serde_json::Value = serde_json::from_str(&evaluate(&ui.web, "JSON.stringify({line:Number(document.querySelector('.source-linked').dataset.sourceStart),top:document.querySelector('.source-linked').getBoundingClientRect().top,anchor:Math.min(120,innerHeight*.25),scroll:scrollY})").unwrap()).unwrap();
    assert_eq!(linked["line"].as_u64(), Some(target_line as u64));
    assert!(
        (linked["top"].as_f64().unwrap() - linked["anchor"].as_f64().unwrap()).abs() < 1.0,
        "{linked}"
    );
    recorder.ivars().borrow_mut().clear();
    ui.sync_to((target_line + 14) as f64, 0, false);
    pump(0.15);
    assert!(
        recorder.ivars().borrow().is_empty(),
        "Programmatic source-to-preview scrolling must not echo back"
    );

    let scroll = NSScrollView::initWithFrame(
        NSScrollView::alloc(mtm),
        NSRect::new(NSPoint::ZERO, NSSize::new(420.0, 360.0)),
    );
    let editor = NSTextView::initWithFrame(
        NSTextView::alloc(mtm),
        NSRect::new(NSPoint::ZERO, NSSize::new(420.0, 360.0)),
    );
    editor.setRichText(false);
    editor.setVerticallyResizable(true);
    editor.setHorizontallyResizable(false);
    editor.setFont(Some(
        &NSFont::fontWithName_size(ns_string!("Menlo"), 14.0).unwrap(),
    ));
    scroll.setDocumentView(Some(&editor));
    editor.setString(&NSString::from_str(&long));
    let layout = unsafe { editor.layoutManager().unwrap() };
    let container = unsafe { editor.textContainer().unwrap() };
    container.setWidthTracksTextView(true);
    container.setHeightTracksTextView(false);
    layout.ensureLayoutForTextContainer(&container);
    editor.setFrameSize(NSSize::new(
        420.0,
        layout.usedRectForTextContainer(&container).size.height
            + editor.textContainerInset().height * 2.0,
    ));

    evaluate(
        &ui.web,
        "scrollTo(0,(document.documentElement.scrollHeight-innerHeight)*.62);'ok'",
    )
    .unwrap();
    let (line, edge) = match message(&recorder, &ui.source.borrow()) {
        scroll_sync::PreviewEvent::Scroll { line, edge } => (line, edge),
        event => panic!("Unexpected {event:?}"),
    };
    assert_eq!(edge, 0);
    scroll_sync::scroll_source(&editor, &scroll, &ui.source.borrow(), line, edge);
    let (round_trip, _) =
        scroll_sync::source_anchor(&editor, &scroll, &ui.source.borrow()).unwrap();
    assert!(
        (round_trip - line).abs() < 0.05,
        "Native wrap mapping: {round_trip} versus {line}"
    );
    assert_eq!(editor.string().to_string(), long);

    // A preview click produces the exact Markdown line range, not an HTML offset.
    recorder.ivars().borrow_mut().clear();
    evaluate(&ui.web,&format!("getSelection().removeAllRanges();document.querySelector('h2[data-source-start=\"{target_line}\"]').click();'ok'")).unwrap();
    let (start, end) = match message(&recorder, &ui.source.borrow()) {
        scroll_sync::PreviewEvent::Click { start, end } => (start, end),
        event => panic!("Unexpected {event:?}"),
    };
    assert_eq!(start, target_line);
    assert_eq!(end, start + 1);
    let range = ui.source.borrow().range(start, end);
    assert_eq!(
        editor.string().substringWithRange(range).to_string().trim(),
        "## Section 12"
    );
    // User selection in preview must remain copyable, without sending an edit jump.
    recorder.ivars().borrow_mut().clear();
    evaluate(&ui.web,&format!("const h=document.querySelector('h2[data-source-start=\"{target_line}\"]');const r=document.createRange();r.selectNodeContents(h);getSelection().addRange(r);h.click();'ok'")).unwrap();
    pump(0.1);
    assert!(recorder.ivars().borrow().is_empty());
    evaluate(&ui.web, "getSelection().removeAllRanges();'ok'").unwrap();

    // Resizing and rendering new content must retain the queued source anchor.
    NSView::setFrameSize(&ui.web, NSSize::new(430.0, 420.0));
    ui.update(format!("{long}\nNew paragraph."), true);
    ui.sync_to(target_line as f64, 0, true);
    wait_for(
        &ui.web,
        "document.body.dataset.renderRevision === '8' && document.body.dataset.renderState === 'ready'",
    );
    assert_eq!(
        evaluate(
            &ui.web,
            "String(document.querySelector('.source-linked').dataset.sourceStart)"
        )
        .unwrap(),
        target_line.to_string()
    );
    let before = evaluate(&ui.web, "String(scrollY)").unwrap();
    evaluate(&ui.web, "window.typeitSyncTo(0,-1,true,1);'ok'").unwrap();
    assert_eq!(
        evaluate(&ui.web, "String(scrollY)").unwrap(),
        before,
        "Ignore stale sync requests"
    );
    ui.sync_to(0.0, -1, false);
    assert_eq!(evaluate(&ui.web, "String(scrollY)").unwrap(), "0");
    ui.sync_to(long.lines().count() as f64, 1, false);
    assert_eq!(
        evaluate(
            &ui.web,
            "String(Math.abs(scrollY-(document.documentElement.scrollHeight-innerHeight))<1)"
        )
        .unwrap(),
        "true"
    );
    println!(
        "Scroll sync: queued anchors, bidirectional UTF-16/TextKit mapping, preview click, copy selection, resize, no echo and stale-version guards passed."
    );
    ui.disconnect();
    println!(
        "WebKit Markdown: nested matrices, AMS, forward/back references, numbering reset, live updates, themes, literal code and safe HTML passed."
    );
}
