use tauri::WebviewWindow;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2_22, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
};
use webview2_com::WebResourceRequestedEventHandler;
use windows::core::{Interface, HSTRING};

const FILTERS: &[&str] = &[
    "*://*.youtube-nocookie.com/*",
    "*://*.youtube.com/*",
    "*://*.googlevideo.com/*",
    "*://*.ytimg.com/*",
];

pub fn install(win: &WebviewWindow) {
    let res = win.with_webview(|wv| unsafe {
        let Ok(core) = wv.controller().CoreWebView2() else {
            return;
        };

        for f in FILTERS {
            let filter = HSTRING::from(*f);
            let added = match core.cast::<ICoreWebView2_22>() {
                Ok(c22) => c22
                    .AddWebResourceRequestedFilterWithRequestSourceKinds(
                        &filter,
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                        COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
                    )
                    .is_ok(),
                Err(_) => false,
            };
            if !added {
                let _ = core
                    .AddWebResourceRequestedFilter(&filter, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL);
            }
        }

        let handler = WebResourceRequestedEventHandler::create(Box::new(|_, args| {
            let Some(args) = args else { return Ok(()) };
            let req = args.Request()?;
            let headers = req.Headers()?;
            let _ = headers.SetHeader(
                &HSTRING::from("Referer"),
                &HSTRING::from("https://www.youtube-nocookie.com"),
            );
            let _ = headers.SetHeader(
                &HSTRING::from("Origin"),
                &HSTRING::from("https://www.youtube-nocookie.com"),
            );
            Ok(())
        }));
        let mut token = Default::default();
        if let Err(e) = core.add_WebResourceRequested(&handler, &mut token) {
            log::warn!("could not install YouTube header hook: {e}");
        }
    });
    if let Err(e) = res {
        log::warn!("with_webview failed: {e}");
    }
}
