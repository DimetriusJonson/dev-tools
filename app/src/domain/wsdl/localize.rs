/// Turns the machine codes the parser and the fetch put in error messages and
/// `warnings` into a locale key and the detail beside it. The keys themselves are
/// resolved by the caller, because `leptos_i18n` reads them at compile time.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ErrorKind {
    MissingClipboard,
    NotUrl,
    Unreachable,
    Timeout,
    TooLarge,
    Malformed,
    NotWsdl,
    Wsdl2,
    NoOperations,
    Cancelled,
    Http,
    Encoding,
    Failed,
}

const ERROR_PREFIXES: [(&str, ErrorKind); 12] = [
    ("not-url:", ErrorKind::NotUrl),
    ("malformed:", ErrorKind::Malformed),
    ("not-wsdl:", ErrorKind::NotWsdl),
    ("wsdl2:", ErrorKind::Wsdl2),
    ("no-operations:", ErrorKind::NoOperations),
    ("cancelled", ErrorKind::Cancelled),
    ("timeout:", ErrorKind::Timeout),
    ("connect:", ErrorKind::Unreachable),
    ("network:", ErrorKind::Unreachable),
    ("http:", ErrorKind::Http),
    ("too-large:", ErrorKind::TooLarge),
    ("encoding:", ErrorKind::Encoding),
];

pub fn classify_error(text: &str) -> (ErrorKind, String) {
    for (prefix, kind) in ERROR_PREFIXES {
        if text.starts_with(prefix) {
            return (kind, text[prefix.len()..].trim().to_owned());
        }
    }
    // A reason the fetch invented on its own is shown verbatim rather than hidden.
    (ErrorKind::Failed, text.to_owned())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WarningKind {
    External,
    NoBinding,
    NoAddress,
    NoPortType,
    NoInput,
    UnknownType,
    Cycle,
    DepthLimit,
    ElementLimit,
}

const WARNING_PREFIXES: [(&str, WarningKind); 9] = [
    ("import-external", WarningKind::External),
    ("no-binding:", WarningKind::NoBinding),
    ("no-address:", WarningKind::NoAddress),
    ("no-port-type:", WarningKind::NoPortType),
    ("no-input:", WarningKind::NoInput),
    ("unknown-type:", WarningKind::UnknownType),
    ("cycle:", WarningKind::Cycle),
    ("depth-limit", WarningKind::DepthLimit),
    ("element-limit", WarningKind::ElementLimit),
];

pub fn classify_warning(warning: &str) -> (WarningKind, String) {
    for (prefix, kind) in WARNING_PREFIXES {
        if warning.starts_with(prefix) {
            return (kind, warning[prefix.len()..].to_owned());
        }
    }
    (WarningKind::UnknownType, warning.to_owned())
}

/// The sentence for one machine code. `leptos_i18n` resolves keys at compile time, so
/// every code needs its own branch rather than a lookup by name.
#[macro_export]
macro_rules! wsdl_warning_line {
    ($i18n:expr, $warning:expr) => {{
        use crate::domain::wsdl::localize::WarningKind;
        let (kind, detail) = crate::domain::wsdl::localize::classify_warning($warning);
        match kind {
            WarningKind::External => t_string!($i18n, wsdl_warning_external).to_owned(),
            WarningKind::NoBinding => {
                t_display!($i18n, wsdl_warning_no_binding, detail).to_string()
            }
            WarningKind::NoAddress => {
                t_display!($i18n, wsdl_warning_no_address, detail).to_string()
            }
            WarningKind::NoPortType => {
                t_display!($i18n, wsdl_warning_no_port_type, detail).to_string()
            }
            WarningKind::NoInput => t_display!($i18n, wsdl_warning_no_input, detail).to_string(),
            WarningKind::UnknownType => {
                t_display!($i18n, wsdl_warning_unknown_type, detail).to_string()
            }
            WarningKind::Cycle => t_display!($i18n, wsdl_warning_cycle, detail).to_string(),
            WarningKind::DepthLimit => t_string!($i18n, wsdl_warning_depth_limit).to_owned(),
            WarningKind::ElementLimit => t_string!($i18n, wsdl_warning_element_limit).to_owned(),
        }
    }};
}

/// The sentence for a failed import or a failed call.
#[macro_export]
macro_rules! wsdl_error_line {
    ($i18n:expr, $text:expr) => {{
        use crate::domain::wsdl::localize::ErrorKind;
        let (kind, detail) = crate::domain::wsdl::localize::classify_error($text);
        match kind {
            ErrorKind::NotUrl => t_display!($i18n, wsdl_err_not_url, detail).to_string(),
            ErrorKind::Unreachable => t_display!($i18n, wsdl_err_unreachable, detail).to_string(),
            ErrorKind::Timeout => t_display!($i18n, wsdl_err_timeout, detail).to_string(),
            ErrorKind::TooLarge => t_display!($i18n, wsdl_err_too_large, detail).to_string(),
            ErrorKind::Malformed => t_display!($i18n, wsdl_err_malformed, detail).to_string(),
            ErrorKind::NotWsdl => t_display!($i18n, wsdl_err_not_wsdl, detail).to_string(),
            ErrorKind::Wsdl2 => t_display!($i18n, wsdl_err_wsdl2, detail).to_string(),
            ErrorKind::NoOperations => {
                t_display!($i18n, wsdl_err_no_operations, detail).to_string()
            }
            ErrorKind::Cancelled => t_string!($i18n, wsdl_err_cancelled).to_owned(),
            ErrorKind::Http => t_display!($i18n, wsdl_err_http, detail).to_string(),
            ErrorKind::Encoding => t_display!($i18n, wsdl_err_encoding, detail).to_string(),
            ErrorKind::Failed => t_display!($i18n, wsdl_err_failed, detail).to_string(),
            ErrorKind::MissingClipboard => t_string!($i18n, wsdl_err_clipboard_missing).to_owned(),
        }
    }};
}
