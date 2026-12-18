use std::path::Path;

use tauri::{Manager, Url, WebviewWindow};
use webview2_com::{
    CoTaskMemPWSTR,
    Microsoft::Web::WebView2::Win32::{
        ICoreWebView2, ICoreWebView2File, ICoreWebView2FileSystemHandle,
        ICoreWebView2WebMessageReceivedEventArgs, ICoreWebView2WebMessageReceivedEventArgs2,
    },
    WebMessageReceivedEventHandler,
};
use windows_core::{Interface, PWSTR};

const MESSAGE: &str = "mcugl:resolve-dropped-files";

pub(crate) fn attach(window: &WebviewWindow) -> tauri::Result<()> {
    let dev_url = window.app_handle().config().build.dev_url.clone();
    window.with_webview(move |webview| {
        // WebView2 keeps the handler until the webview closes, and calls it on the UI thread.
        let result = unsafe {
            webview.controller().CoreWebView2().and_then(|webview| {
                let handler =
                    WebMessageReceivedEventHandler::create(Box::new(move |sender, args| {
                        if let (Some(sender), Some(args)) = (sender, args) {
                            receive(&sender, &args, dev_url.as_ref())?;
                        }
                        Ok(())
                    }));
                let mut token = 0;
                webview.add_WebMessageReceived(&handler, &mut token)
            })
        };
        if let Err(error) = result {
            eprintln!("无法注册 WebView2 文件拖放处理程序：{error}");
        }
    })
}

fn receive(
    sender: &ICoreWebView2,
    args: &ICoreWebView2WebMessageReceivedEventArgs,
    dev_url: Option<&Url>,
) -> windows_core::Result<()> {
    // The same event also carries Tauri's normal IPC and must leave those messages alone.
    let message = read_string(|value| unsafe { args.TryGetWebMessageAsString(value) });
    if !matches!(message.as_deref(), Ok(MESSAGE)) {
        return Ok(());
    }

    let source = read_string(|value| unsafe { args.Source(value) })?;
    let current = read_string(|value| unsafe { sender.Source(value) })?;
    let (Ok(source), Ok(current)) = (Url::parse(&source), Url::parse(&current)) else {
        return Ok(());
    };
    let official = source.scheme() == "http"
        && source.host_str() == Some("tauri.localhost")
        && source.port().is_none();
    let dev = tauri::is_dev() && dev_url.is_some_and(|url| url.origin() == source.origin());
    if source != current || !(official || dev) {
        return Ok(());
    }

    let paths = dropped_paths(args).unwrap_or_default();
    let response = serde_json::json!({ "kind": "mcugl:dropped-files", "paths": paths });
    let response = CoTaskMemPWSTR::from(response.to_string().as_str());
    unsafe { sender.PostWebMessageAsJson(*response.as_ref().as_pcwstr()) }
}

fn read_string(
    read: impl FnOnce(&mut PWSTR) -> windows_core::Result<()>,
) -> windows_core::Result<String> {
    let mut pointer = PWSTR::null();
    let result = read(&mut pointer);
    let value = CoTaskMemPWSTR::from(pointer);
    result.map(|()| value.to_string())
}

fn dropped_paths(
    args: &ICoreWebView2WebMessageReceivedEventArgs,
) -> windows_core::Result<Vec<String>> {
    let args = args.cast::<ICoreWebView2WebMessageReceivedEventArgs2>()?;
    let objects = unsafe { args.AdditionalObjects()? };
    let mut count = 0;
    unsafe { objects.Count(&mut count)? };
    // Two paths are enough to distinguish a single drop from a multi-selection in the UI.
    let mut paths = Vec::new();
    for index in 0..count.min(2) {
        let object = unsafe { objects.GetValueAtIndex(index)? };
        let path = read_string(|value| unsafe {
            if let Ok(file) = object.cast::<ICoreWebView2File>() {
                file.Path(value)
            } else {
                object.cast::<ICoreWebView2FileSystemHandle>()?.Path(value)
            }
        })?;
        if !Path::new(&path).is_absolute() {
            return Ok(Vec::new());
        }
        paths.push(path);
    }
    Ok(paths)
}
