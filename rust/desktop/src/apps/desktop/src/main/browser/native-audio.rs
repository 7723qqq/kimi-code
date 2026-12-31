pub fn set_native_browser_muted(raw: &wry::WebView, muted: bool) -> Result<(), String> {
    let actual = platform::set_muted(raw, muted)?;
    if actual != muted {
        return Err(format!(
            "Native browser audio mute readback mismatch: requested {muted}, observed {actual}"
        ));
    }
    Ok(())
}

pub fn native_browser_muted(raw: &wry::WebView) -> Result<bool, String> {
    platform::muted(raw)
}

pub fn native_browser_mute_capability(raw: &wry::WebView) -> Result<(), String> {
    native_browser_muted(raw).map(|_| ())
}

#[cfg(target_os = "windows")]
mod platform {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_8;
    use windows::core::{Interface, BOOL};
    use wry::WebViewExtWindows;

    fn webview(raw: &wry::WebView) -> Result<ICoreWebView2_8, String> {
        raw.webview().cast().map_err(|error| {
            format!("Native browser audio muting requires WebView2 ICoreWebView2_8: {error}")
        })
    }

    fn read_muted(view: &ICoreWebView2_8) -> Result<bool, String> {
        let mut muted = BOOL::default();
        // SAFETY: The UI-thread webview is live and the BOOL output remains valid for this call.
        unsafe { view.IsMuted(&mut muted) }
            .map_err(|error| format!("WebView2 IsMuted failed: {error}"))?;
        Ok(muted.as_bool())
    }

    pub(super) fn muted(raw: &wry::WebView) -> Result<bool, String> {
        read_muted(&webview(raw)?)
    }

    pub(super) fn set_muted(raw: &wry::WebView, muted: bool) -> Result<bool, String> {
        let view = webview(raw)?;
        // SAFETY: QueryInterface established support on the live UI-thread webview.
        unsafe { view.SetIsMuted(muted) }
            .map_err(|error| format!("WebView2 SetIsMuted failed: {error}"))?;
        read_muted(&view)
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use webkit2gtk::WebViewExt;
    use wry::WebViewExtUnix;

    pub(super) fn muted(raw: &wry::WebView) -> Result<bool, String> {
        Ok(raw.webview().is_muted())
    }

    pub(super) fn set_muted(raw: &wry::WebView, muted: bool) -> Result<bool, String> {
        let view = raw.webview();
        view.set_is_muted(muted);
        Ok(view.is_muted())
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use objc2::exception::catch;
    use objc2::rc::Retained;
    use objc2::{msg_send, sel};
    use objc2_foundation::{MainThreadMarker, NSObjectProtocol};
    use objc2_web_kit::WKWebView;
    use std::panic::AssertUnwindSafe;
    use wry::WebViewExtMacOS;

    // WKWebViewPrivate.h defines _WKMediaMutedState as NS_OPTIONS(NSUInteger, ...).
    const AUDIO_MUTED: usize = 1 << 0;

    fn webview(raw: &wry::WebView) -> Result<Retained<WKWebView>, String> {
        let _ = MainThreadMarker::new()
            .ok_or("Native browser audio muting requires the macOS main thread")?;
        let view: Retained<WKWebView> = raw.webview().into_super();
        if !view.respondsToSelector(sel!(_mediaMutedState)) {
            return Err("WKWebView audio muting SPI _mediaMutedState is unavailable".to_string());
        }
        if !view.respondsToSelector(sel!(_setPageMuted:)) {
            return Err("WKWebView audio muting SPI _setPageMuted: is unavailable".to_string());
        }
        Ok(view)
    }

    fn read_state(view: &WKWebView) -> Result<usize, String> {
        // SAFETY: webview checked selector availability; NSUInteger has usize's ABI.
        catch(AssertUnwindSafe(|| unsafe { msg_send![view, _mediaMutedState] }))
            .map_err(|error| format!("WKWebView _mediaMutedState failed: {error:?}"))
    }

    pub(super) fn muted(raw: &wry::WebView) -> Result<bool, String> {
        let view = webview(raw)?;
        Ok(read_state(&view)? & AUDIO_MUTED != 0)
    }

    pub(super) fn set_muted(raw: &wry::WebView, muted: bool) -> Result<bool, String> {
        let view = webview(raw)?;
        let previous = read_state(&view)?;
        let requested = if muted { previous | AUDIO_MUTED } else { previous & !AUDIO_MUTED };
        if requested != previous {
            // SAFETY: webview checked the SPI selector and its argument is an NSUInteger bitmask.
            catch(AssertUnwindSafe(|| unsafe {
                let _: () = msg_send![&*view, _setPageMuted: requested];
            }))
            .map_err(|error| format!("WKWebView _setPageMuted: failed: {error:?}"))?;
        }
        let actual = read_state(&view)?;
        if actual & !AUDIO_MUTED != previous & !AUDIO_MUTED {
            return Err(format!(
                "WKWebView audio muting changed other mute flags: previous {previous:#x}, observed {actual:#x}"
            ));
        }
        Ok(actual & AUDIO_MUTED != 0)
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
mod platform {
    pub(super) fn muted(_raw: &wry::WebView) -> Result<bool, String> {
        Err("Native browser audio muting is unavailable on this platform".to_string())
    }

    pub(super) fn set_muted(_raw: &wry::WebView, _muted: bool) -> Result<bool, String> {
        Err("Native browser audio muting is unavailable on this platform".to_string())
    }
}
